//! In-memory L3250 used by the demo mode and the tests. It answers with the same packets as a real
//! L3250, including protocol revision 0x10 and a zero initial credit.

use crate::{BytePort, Done};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::sleep;
use std::time::Duration;

#[derive(Clone)]
pub struct State {
    pub memory: HashMap<u16, u8>,
    pub writes: Vec<u16>,
    pub state: u8,
    pub error: Option<u8>,
    /// Black, cyan, magenta, yellow. A real L3250 sends 0x69, which means it does not track them.
    pub inks: [u8; 4],
    /// The printer answers OK for this address but keeps the old value.
    pub ignored_write: Option<u16>,
    pub service_mode: bool,
    pub last_job: Vec<u8>,
    /// Data received on the print channel of a service session.
    pub last_service_data: Option<Vec<u8>>,
    /// How many status checks a cleaning lasts. Zero means the printer ignores the command.
    pub cleaning_checks: u32,
    /// How many status checks stay unanswered while the printer cleans.
    pub lost_replies: u32,
    cleaning_left: u32,
}

#[derive(Clone)]
pub struct Simulated(Arc<Mutex<State>>);

impl Simulated {
    pub fn new(serial: &str) -> Simulated {
        let mut memory = HashMap::new();
        let blocks: [(u16, &[u8]); 10] = [
            (0x0A, &[0x49, 0x2C]),
            (0x2F, &[0, 0x49, 0x17, 0x40, 0x02, 0x49, 0x17, 0x5E, 0x5E]),
            (0x5A, &[2]),
            (0x5F, &[0x10, 0x10, 0x0A, 0x09, 0x0A, 0x09, 0x13, 0x13, 0, 0, 4, 4, 4, 0, 0, 0, 0xE0, 0x24, 0]),
            (0x82, &[0xCC, 0x50, 0x01]),
            (0xFC, &[0x64, 0, 0, 0x5E]),
            (0x120, &[0x1F]),
            (0x730, &[0xBA]),
            (0x1C, &[0]),
            (0x644, serial.as_bytes()),
        ];
        for (start, values) in blocks {
            for (i, value) in values.iter().enumerate() {
                memory.insert(start + i as u16, *value);
            }
        }
        Simulated(Arc::new(Mutex::new(State {
            memory,
            writes: Vec::new(),
            state: 4,
            error: None,
            inks: [0x69; 4],
            ignored_write: None,
            service_mode: false,
            last_job: Vec::new(),
            last_service_data: None,
            cleaning_checks: 3,
            lost_replies: 0,
            cleaning_left: 0,
        })))
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A copy of the present state, so looking at it never holds the printer up.
    pub fn view(&self) -> State {
        self.lock().clone()
    }

    pub fn connect(&self) -> Box<dyn BytePort> {
        Box::new(Port { printer: self.clone(), output: VecDeque::new() })
    }
}

struct Port {
    printer: Simulated,
    output: VecDeque<Vec<u8>>,
}

impl BytePort for Port {
    fn read(&mut self, _timeout_ms: u32) -> Done<Vec<u8>> {
        let next = self.output.pop_front();
        if next.is_none() {
            sleep(Duration::from_millis(1));
        }
        Ok(next.unwrap_or_default())
    }

    fn write(&mut self, data: &[u8], _timeout_ms: u32) -> Done<()> {
        let shared = self.printer.clone();
        let mut s = shared.lock();
        if !s.service_mode {
            if data.ends_with(b"@EJL 1284.4\n@EJL\n@EJL\n") {
                s.service_mode = true;
                self.output.push_back(vec![0, 0, 0, 8, 1, 0, 0xC5, 0]);
            } else {
                s.last_job.extend_from_slice(data);
            }
            return Ok(());
        }
        let payload = &data[6..];
        match data[0] {
            0 => {
                if let Some(reply) = s.transaction(payload) {
                    self.reply(0, reply);
                }
            }
            0x40 => s.service_data(payload),
            _ if payload[0] == b's' && s.cleaning_left > 0 && s.lost_replies > 0 => s.lost_replies -= 1,
            _ => {
                let reply = s.control(payload);
                self.reply(2, reply);
            }
        }
        Ok(())
    }
}

impl Port {
    fn reply(&mut self, socket: u8, payload: Vec<u8>) {
        let length = payload.len() + 6;
        let mut packet = vec![socket, socket, (length >> 8) as u8, length as u8, (socket == 0) as u8, 0];
        packet.extend(payload);
        // Real USB transfers can split a packet, so the simulator always does.
        let rest = packet.split_off(packet.len() / 2);
        self.output.push_back(packet);
        self.output.push_back(rest);
    }
}

impl State {
    fn service_data(&mut self, p: &[u8]) {
        self.last_service_data = Some(p.to_vec());
        let cleaning = p.len() == 11 && p[..2] == [0x1B, b'|'] && p[7..10] == [0x84, 0x7B, 0x42];
        if cleaning && self.cleaning_checks > 0 {
            self.cleaning_left = self.cleaning_checks;
            self.state = 7;
        }
    }

    fn transaction(&mut self, p: &[u8]) -> Option<Vec<u8>> {
        let socket = p.get(1).copied().unwrap_or(0);
        Some(match p[0] {
            0x00 => vec![0x80, if p[1] == 0x10 { 0 } else { 2 }, 0x10],
            0x09 => [&[0x89, 0, 2][..], b"EPSON-CTRL"].concat(),
            0x01 => vec![0x81, 0, socket, socket, 2, 0, 2, 0, 0, 0],
            0x03 => vec![0x83, 0, socket, socket],
            0x04 => vec![0x84, 0, socket, socket, 0, 1],
            0x02 => vec![0x82, 0, socket, socket],
            0x08 => {
                self.service_mode = false;
                vec![0x88, 0]
            }
            _ => return None,
        })
    }

    fn control(&mut self, p: &[u8]) -> Vec<u8> {
        match p[0] {
            b's' => {
                if self.cleaning_left > 0 {
                    self.cleaning_left -= 1;
                    if self.cleaning_left == 0 {
                        self.state = 4;
                    }
                }
                let mut body = vec![1, 1, self.state];
                if let Some(error) = self.error {
                    body.extend([2, 1, error]);
                }
                let [black, cyan, magenta, yellow] = self.inks;
                body.extend([0x0F, 13, 3, 1, 0, black, 5, 3, yellow, 4, 2, magenta, 3, 1, cyan]);
                body.extend([0x36, 12, 255, 255, 255, 255, 255, 255, 255, 255, 0x75, 4, 0, 0]);
                [&b"@BDC ST2\r\n"[..], &[body.len() as u8, 0], &body].concat()
            }
            b'v' => b"vi:00:XF26P8;\x0C".to_vec(),
            _ if p[6] == 0xA7 => b"||:A7:OK;\x0C".to_vec(),
            _ if p[4..6] != [0x4A, 0x36] => b"||:41:NA;\x0C".to_vec(),
            _ => {
                let address = u16::from_le_bytes([p[9], p[10]]);
                if p[6] == 0x41 {
                    let value = self.memory.get(&address).copied().unwrap_or(0);
                    return format!("@BDC PS\r\nEE:{address:04X}{value:02X};\x0C").into_bytes();
                }
                if p.len() != 20 || &p[12..] != b"Nbsjcbzb" {
                    return b"||:42:NA;\x0C".to_vec();
                }
                self.writes.push(address);
                if self.ignored_write != Some(address) {
                    self.memory.insert(address, p[11]);
                }
                b"||:42:OK;\x0C".to_vec()
            }
        }
    }
}
