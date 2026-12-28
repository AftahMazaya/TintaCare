//! macOS and Linux: talks to the printer interface directly. The system's own printer driver gives
//! the interface up for as long as the line is open and gets it back afterwards.

use super::{model_of, UsbPrinter};
use crate::{BytePort, Done, Fail};
use nusb::descriptors::TransferType;
use nusb::transfer::{Buffer, Bulk, ControlIn, ControlType, Direction, In, Out, Recipient, TransferError};
use nusb::{DeviceInfo, Endpoint, Interface, MaybeFuture};
use std::time::Duration;

const EPSON: u16 = 0x04B8;
const PRINTER_CLASS: u8 = 7;

pub struct UsbPort {
    interface: Interface,
    alternate: u8,
    output: Endpoint<Bulk, Out>,
    input: Endpoint<Bulk, In>,
}

fn devices() -> Vec<DeviceInfo> {
    let list = nusb::list_devices().wait().map(|all| all.collect::<Vec<_>>()).unwrap_or_default();
    list.into_iter().filter(|d| d.vendor_id() == EPSON && d.interfaces().any(|i| i.class() == PRINTER_CLASS)).collect()
}

fn path_of(device: &DeviceInfo) -> String {
    format!("{}:{}", device.bus_id(), device.device_address())
}

pub fn list_epson() -> Vec<UsbPrinter> {
    devices()
        .iter()
        .map(|device| {
            let path = path_of(device);
            // The name that the device reports itself also works while another program uses the printer.
            let id = UsbPort::open(&path).and_then(|port| port.device_id()).unwrap_or_default();
            let model = model_of(&id).or_else(|| device.product_string().map(str::to_string));
            UsbPrinter { path, model }
        })
        .collect()
}

impl UsbPort {
    pub fn open(path: &str) -> Done<UsbPort> {
        let blocked = || {
            Fail::Printer(if cfg!(target_os = "linux") {
                "Printer tidak bisa dibuka. Pastikan tidak ada dokumen yang sedang dicetak, dan pasang aturan izin USB dari README.".into()
            } else {
                "Printer tidak bisa dibuka. Pastikan tidak ada dokumen yang sedang dicetak.".to_string()
            })
        };
        let info = devices()
            .into_iter()
            .find(|d| path_of(d) == path)
            .ok_or_else(|| Fail::Printer("Printer tidak ditemukan. Cek kabel USB dan pastikan printer menyala.".into()))?;
        let number = info
            .interfaces()
            .find(|i| i.class() == PRINTER_CLASS)
            .map(|i| i.interface_number())
            .ok_or_else(blocked)?;
        let device = info.open().wait().map_err(|_| blocked())?;
        let interface = device.detach_and_claim_interface(number).wait().map_err(|_| blocked())?;

        let mut choice = None;
        for setting in interface.descriptors().filter(|s| s.class() == PRINTER_CLASS) {
            let find = |direction| {
                setting
                    .endpoints()
                    .find(|e| e.transfer_type() == TransferType::Bulk && e.direction() == direction)
                    .map(|e| e.address())
            };
            if let (Some(output), Some(input)) = (find(Direction::Out), find(Direction::In)) {
                choice = Some((setting.alternate_setting(), output, input));
                break;
            }
        }
        let (alternate, output, input) = choice.ok_or_else(blocked)?;
        if alternate != 0 {
            interface.set_alt_setting(alternate).wait().map_err(|_| blocked())?;
        }
        Ok(UsbPort {
            output: interface.endpoint(output).map_err(|_| blocked())?,
            input: interface.endpoint(input).map_err(|_| blocked())?,
            interface,
            alternate,
        })
    }

    fn device_id(&self) -> Done<String> {
        let request = ControlIn {
            control_type: ControlType::Class,
            recipient: Recipient::Interface,
            request: 0,
            value: 0,
            index: (self.interface.interface_number() as u16) << 8 | self.alternate as u16,
            length: 1024,
        };
        let answer = self.interface.control_in(request, Duration::from_secs(3)).wait().map_err(|_| lost())?;
        // The first two bytes hold the length of the whole string.
        let text = answer.get(2..).unwrap_or_default();
        Ok(String::from_utf8_lossy(text).trim_end_matches('\0').to_string())
    }
}

impl BytePort for UsbPort {
    fn write(&mut self, data: &[u8], timeout_ms: u32) -> Done<()> {
        let done = self.output.transfer_blocking(data.to_vec().into(), Duration::from_millis(timeout_ms as u64));
        if done.status.is_err() || done.actual_len != data.len() {
            return Fail::printer("Printer tidak menerima perintah. Cek kabel USB dan pastikan printer menyala.");
        }
        Ok(())
    }

    fn read(&mut self, timeout_ms: u32) -> Done<Vec<u8>> {
        // A read has to ask for whole USB packets.
        let size = 4096usize.next_multiple_of(self.input.max_packet_size());
        let done = self.input.transfer_blocking(Buffer::new(size), Duration::from_millis(timeout_ms as u64));
        match done.status {
            Ok(()) | Err(TransferError::Cancelled) => Ok(done.buffer[..done.actual_len].to_vec()),
            Err(_) => Err(lost()),
        }
    }
}

fn lost() -> Fail {
    Fail::Printer("Komunikasi USB terputus.".into())
}