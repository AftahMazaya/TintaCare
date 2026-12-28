//! The Windows print queue of the USB printer.

use crate::wide;
use crate::{Done, Fail};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::Printing::{
    ClosePrinter, EnumPrintersW, GetPrinterW, OpenPrinterW, PRINTER_ENUM_LOCAL, PRINTER_HANDLE, PRINTER_INFO_2W,
};

/// The name of the queue that prints to this model over USB.
pub fn usb_queue(model: &str) -> Done<String> {
    let mut needed = 0;
    let mut count = 0;
    unsafe { EnumPrintersW(PRINTER_ENUM_LOCAL, null(), 2, null_mut(), 0, &mut needed, &mut count) };
    // The structures hold pointers, so the memory has to be aligned for them.
    let mut memory = vec![0u64; needed as usize / 8 + 1];
    let ok = unsafe {
        EnumPrintersW(PRINTER_ENUM_LOCAL, null(), 2, memory.as_mut_ptr().cast(), needed, &mut needed, &mut count)
    };
    if ok != 0 {
        let list = unsafe { std::slice::from_raw_parts(memory.as_ptr().cast::<PRINTER_INFO_2W>(), count as usize) };
        for printer in list {
            let (name, port) = unsafe { (read(printer.pPrinterName), read(printer.pPortName)) };
            if port.to_ascii_uppercase().starts_with("USB") && name.to_ascii_uppercase().contains(model) {
                return Ok(name);
            }
        }
    }
    Fail::printer(format!("Driver Epson {model} untuk USB belum terpasang di Windows. Pasang drivernya dari situs Epson."))
}

/// How many documents wait in the queue, including the one being printed.
pub fn waiting(queue: &str) -> Option<u32> {
    unsafe {
        let mut printer: PRINTER_HANDLE = std::mem::zeroed();
        if OpenPrinterW(wide(queue).as_ptr(), &mut printer, null()) == 0 {
            return None;
        }
        let mut needed = 0;
        GetPrinterW(printer, 2, null_mut(), 0, &mut needed);
        let mut memory = vec![0u64; needed as usize / 8 + 1];
        let ok = GetPrinterW(printer, 2, memory.as_mut_ptr().cast(), needed, &mut needed);
        ClosePrinter(printer);
        (ok != 0 && needed as usize >= std::mem::size_of::<PRINTER_INFO_2W>())
            .then(|| (*memory.as_ptr().cast::<PRINTER_INFO_2W>()).cJobs)
    }
}

unsafe fn read(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    let length = (0..).take_while(|&i| *text.add(i) != 0).count();
    String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
}
