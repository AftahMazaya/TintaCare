//! Minimal IEEE 1284.4 ("D4") client. It opens the EPSON-CTRL channel, exchanges messages on it and
//! always returns the printer to normal printing mode when dropped.
//! Packet: psid, ssid, length (big-endian, includes this header), credit, control, payload.

use crate::{BytePort, Done, Fail};
use std::thread::sleep;
use std::time::{Duration, Instant};

const HEADER: usize = 6;
const TIMEOUT_MS: u32 = 4000;
const PACKET_SIZE: usize = 0x0200;
const DATA_SOCKET: u8 = 0x40;
const ENTER: &[u8] = b"\0\0\0\x1B\x01@EJL 1284.4\n@EJL\n@EJL\n";
const ENTER_REPLY: &[u8] = &[0, 0, 0, 8, 1, 0, 0xC5, 0];

pub struct D4Link {
    port: Box<dyn BytePort>,
    input: Vec<u8>,
    socket: u8,
    revision: u8,
    credit: i32,
    open: bool,
    entered: bool,
    data_open: bool,
}

struct Packet {
    socket: u8,
    payload: Vec<u8>,
}

impl D4Link {
    pub fn open(port: Box<dyn BytePort>) -> Done<D4Link> {
        let mut link = D4Link {
            port,
            input: Vec::new(),
            socket: 0,
            revision: 0,
            credit: 0,
            open: false,
            entered: false,
            data_open: false,
        };
        // An early return drops the link, which takes the printer out of service mode again.
        link.enter()?;
        link.initialise()?;
        link.open_control_channel()?;
        Ok(link)
    }

    pub fn transact(&mut self, payload: &[u8], complete: fn(&[u8]) -> bool) -> Done<Vec<u8>> {
        assert!(payload.len() + HEADER <= PACKET_SIZE);
        self.request_credit()?;
        self.send(self.socket, payload, 1)?;
        self.credit -= 1;

        let mut message = Vec::new();
        let clock = Instant::now();
        while let Some(left) = remaining(clock, TIMEOUT_MS) {
            let Some(packet) = self.receive(left)? else { break };
            if packet.socket != self.socket || packet.payload.is_empty() {
                continue;
            }
            message.extend(packet.payload);
            if complete(&message) {
                return Ok(message);
            }
        }
        Fail::printer("Printer tidak menjawab. Matikan printer 10 detik, nyalakan lagi, lalu coba ulang.")
    }

    /// Sends print data while the service session stays open, as the adjustment program does.
    pub fn send_data(&mut self, data: &[u8]) -> Done<()> {
        assert!(data.len() + HEADER <= PACKET_SIZE);
        if !self.data_open {
            let reply = self.command(0x01, &self.open_request(DATA_SOCKET))?;
            if reply.len() < 2 || reply[1] != 0 {
                return Fail::printer(format!("Kanal data ditolak (kode {}).", hex(&reply, 1)));
            }
            self.data_open = true;
        }

        let clock = Instant::now();
        loop {
            let ask: &[u8] = if self.revision == 0x10 {
                &[DATA_SOCKET, DATA_SOCKET, 0xFF, 0xFF, 0, 100]
            } else {
                &[DATA_SOCKET, DATA_SOCKET, 0, 1]
            };
            if granted(&self.command(0x04, ask)?) > 0 {
                break;
            }
            if remaining(clock, TIMEOUT_MS).is_none() {
                return Fail::printer("Printer sedang sibuk. Tunggu sebentar lalu coba lagi.");
            }
            sleep(Duration::from_millis(50));
        }
        // The printer may answer on this channel; without credit it could stall.
        self.command(0x03, &[DATA_SOCKET, DATA_SOCKET, 0, 100])?;
        self.send(DATA_SOCKET, data, 0)
    }

    fn enter(&mut self) -> Done<()> {
        for _ in 0..20 {
            if self.port.read(60)?.is_empty() {
                break;
            }
        }
        self.entered = true;
        self.port.write(ENTER, TIMEOUT_MS)?;
        let clock = Instant::now();
        while remaining(clock, TIMEOUT_MS).is_some() {
            let more = self.port.read(500)?;
            self.input.extend(more);
            if let Some(at) = self.input.windows(ENTER_REPLY.len()).position(|w| w == ENTER_REPLY) {
                self.input.drain(..at + ENTER_REPLY.len());
                return Ok(());
            }
        }
        Fail::printer("Printer tidak masuk ke mode servis. Pastikan printer menyala dan tidak sedang mencetak.")
    }

    fn initialise(&mut self) -> Done<()> {
        let mut reply = Vec::new();
        for revision in [0x20, 0x10] {
            self.revision = revision;
            reply = self.command(0x00, &[revision])?;
            match reply.get(1) {
                Some(0) => return Ok(()),
                // Result 2 means the printer speaks another protocol revision.
                Some(2) => continue,
                _ => break,
            }
        }
        Fail::printer(format!("Printer menolak sesi servis (kode {}).", hex(&reply, 1)))
    }

    fn open_control_channel(&mut self) -> Done<()> {
        let id = self.command(0x09, b"EPSON-CTRL")?;
        if id.len() < 3 || id[1] != 0 {
            return Fail::printer("Kanal kontrol tidak ditemukan pada printer ini.");
        }
        self.socket = id[2];
        let reply = self.command(0x01, &self.open_request(self.socket))?;
        if reply.len() < 10 || reply[1] != 0 {
            return Fail::printer(format!("Kanal kontrol ditolak (kode {}).", hex(&reply, 1)));
        }
        // The granted credit is always last; revision 0x10 leaves out the field before it.
        self.credit = be16(&reply[reply.len() - 2..]);
        self.open = true;
        Ok(())
    }

    fn open_request(&self, socket: u8) -> Vec<u8> {
        let (high, low) = ((PACKET_SIZE >> 8) as u8, PACKET_SIZE as u8);
        let mut request = vec![socket, socket, high, low, high, low, 0, 0];
        // Revision 0x10 has one more field: the initial credit.
        if self.revision == 0x10 {
            request.extend([0, 0]);
        }
        request
    }

    fn request_credit(&mut self) -> Done<()> {
        let clock = Instant::now();
        while self.credit <= 0 {
            let (s, old) = (self.socket, self.revision == 0x10);
            let reply = if old {
                self.command(0x04, &[s, s, 0, 0x80, 0xFF, 0xFF])?
            } else {
                self.command(0x04, &[s, s, 0, 1])?
            };
            self.credit += granted(&reply);
            if self.credit <= 0 {
                if remaining(clock, TIMEOUT_MS).is_none() {
                    return Fail::printer("Printer sedang sibuk. Tunggu sebentar lalu coba lagi.");
                }
                sleep(Duration::from_millis(50));
            }
        }
        Ok(())
    }

    fn command(&mut self, code: u8, arguments: &[u8]) -> Done<Vec<u8>> {
        let mut message = vec![code];
        message.extend_from_slice(arguments);
        self.send(0, &message, 1)?;
        let clock = Instant::now();
        while let Some(left) = remaining(clock, TIMEOUT_MS) {
            let Some(packet) = self.receive(left)? else { break };
            if packet.socket != 0 || packet.payload.is_empty() {
                continue;
            }
            if packet.payload[0] == code | 0x80 {
                return Ok(packet.payload);
            }
            if packet.payload[0] == 0x7F {
                return Fail::printer(format!("Printer melaporkan kesalahan protokol ({}).", hex(&packet.payload, 1)));
            }
        }
        Fail::printer("Printer tidak menjawab perintah servis.")
    }

    fn send(&mut self, socket: u8, payload: &[u8], credit: u8) -> Done<()> {
        let length = payload.len() + HEADER;
        let mut packet = vec![socket, socket, (length >> 8) as u8, length as u8, credit, 0];
        packet.extend_from_slice(payload);
        self.port.write(&packet, TIMEOUT_MS)
    }

    fn receive(&mut self, timeout_ms: u32) -> Done<Option<Packet>> {
        let clock = Instant::now();
        loop {
            if self.input.len() >= HEADER {
                let length = be16(&self.input[2..]) as usize;
                if length < HEADER {
                    return Fail::printer("Jawaban printer rusak.");
                }
                if self.input.len() >= length {
                    let raw: Vec<u8> = self.input.drain(..length).collect();
                    let packet = Packet { socket: raw[0], payload: raw[HEADER..].to_vec() };
                    if packet.socket == self.socket && self.socket != 0 {
                        self.credit += raw[4] as i32;
                    }
                    if !self.handle_unsolicited(&packet)? {
                        return Ok(Some(packet));
                    }
                    continue;
                }
            }
            let Some(left) = remaining(clock, timeout_ms) else { return Ok(None) };
            let more = self.port.read(left)?;
            self.input.extend(more);
        }
    }

    /// The printer may grant or ask for credit at any time; both must be acknowledged.
    fn handle_unsolicited(&mut self, packet: &Packet) -> Done<bool> {
        let p = &packet.payload;
        if packet.socket != 0 || p.len() < 5 {
            return Ok(false);
        }
        match p[0] {
            0x03 => {
                if p[1] == self.socket {
                    self.credit += be16(&p[3..]);
                }
                self.send(0, &[0x83, 0, p[1], p[2]], 1)?;
                Ok(true)
            }
            0x04 => {
                self.send(0, &[0x84, 0, p[1], p[2], 0, 1], 1)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn close(&mut self, socket: u8) {
        let whole = [socket, socket, 0];
        let arguments = if self.revision == 0x10 { &whole[..] } else { &whole[..2] };
        let _ = self.command(0x02, arguments);
    }
}

impl Drop for D4Link {
    fn drop(&mut self) {
        if !self.entered {
            return;
        }
        if self.data_open {
            self.close(DATA_SOCKET);
        }
        if self.open {
            self.close(self.socket);
        }
        let _ = self.command(0x08, &[]);
    }
}

fn remaining(clock: Instant, timeout_ms: u32) -> Option<u32> {
    let left = timeout_ms.saturating_sub(clock.elapsed().as_millis() as u32);
    (left > 0).then_some(left)
}

fn granted(reply: &[u8]) -> i32 {
    if reply.len() >= 6 && reply[1] == 0 { be16(&reply[4..]) } else { 0 }
}

fn be16(data: &[u8]) -> i32 {
    (data[0] as i32) << 8 | data[1] as i32
}

fn hex(data: &[u8], index: usize) -> String {
    data.get(index).map_or("?".into(), |b| format!("{b:02X}"))
}
