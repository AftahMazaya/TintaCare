//! Talks to a USB printer through Windows' own usbprint.sys driver. No custom driver, no administrator
//! rights and no change to the installed printer driver.

use super::{model_of, UsbPrinter};
use crate::wide;
use crate::{BytePort, Done, Fail};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HDEVINFO, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, GENERIC_READ, GENERIC_WRITE, HANDLE,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows_sys::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};

const USB_PRINT: GUID = GUID::from_u128(0x28d78fad_5a12_11d1_ae5b_0000f803a8c2);
const IOCTL_GET_1284_ID: u32 = 0x0022_0034;

pub struct UsbPort(Handle);

struct Handle(HANDLE);

// A handle belongs to the process, not to the thread that opened it.
unsafe impl Send for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

impl UsbPort {
    pub fn open(path: &str) -> Done<UsbPort> {
        let handle = unsafe {
            CreateFileW(
                wide(path).as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Fail::printer(
                "Printer tidak bisa dibuka. Tutup jendela Epson lain dan pastikan tidak ada dokumen yang sedang dicetak.",
            );
        }
        Ok(UsbPort(Handle(handle)))
    }

    fn device_id(&self) -> Done<String> {
        let mut buffer = [0u8; 1024];
        let (pointer, size) = (buffer.as_mut_ptr(), buffer.len() as u32);
        let count = self.run(3000, |handle, overlapped| unsafe {
            DeviceIoControl(handle, IOCTL_GET_1284_ID, null(), 0, pointer.cast(), size, null_mut(), overlapped)
        })?;
        // The first two bytes hold the length of the whole string.
        let text = buffer.get(2..count).unwrap_or_default();
        Ok(String::from_utf8_lossy(text).trim_end_matches('\0').to_string())
    }

    /// Runs one overlapped call and returns the byte count, or 0 on timeout. The buffer that the call
    /// uses must stay alive until this returns, which every caller guarantees by owning it.
    fn run(&self, timeout_ms: u32, call: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32) -> Done<usize> {
        let lost = || Fail::Printer("Komunikasi USB terputus.".into());
        unsafe {
            let event = CreateEventW(null(), 1, 0, null());
            if event.is_null() {
                return Err(lost());
            }
            let event = Handle(event);
            let mut overlapped: OVERLAPPED = zeroed();
            overlapped.hEvent = event.0;
            if call(self.0 .0, &mut overlapped) == 0 && GetLastError() != ERROR_IO_PENDING {
                return Err(lost());
            }
            if WaitForSingleObject(event.0, timeout_ms) != 0 {
                CancelIoEx(self.0 .0, &overlapped);
            }
            // Waiting here keeps the buffers alive until the driver has released them.
            let mut count = 0;
            if GetOverlappedResult(self.0 .0, &overlapped, &mut count, 1) != 0 {
                return Ok(count as usize);
            }
            if GetLastError() == ERROR_OPERATION_ABORTED { Ok(0) } else { Err(lost()) }
        }
    }
}

impl BytePort for UsbPort {
    fn write(&mut self, data: &[u8], timeout_ms: u32) -> Done<()> {
        let count = self.run(timeout_ms, |handle, overlapped| unsafe {
            WriteFile(handle, data.as_ptr(), data.len() as u32, null_mut(), overlapped)
        })?;
        if count != data.len() {
            return Fail::printer("Printer tidak menerima perintah. Cek kabel USB dan pastikan printer menyala.");
        }
        Ok(())
    }

    fn read(&mut self, timeout_ms: u32) -> Done<Vec<u8>> {
        let clock = Instant::now();
        let mut buffer = vec![0u8; 4096];
        loop {
            let left = timeout_ms.saturating_sub(clock.elapsed().as_millis() as u32).max(1);
            let (pointer, size) = (buffer.as_mut_ptr(), buffer.len() as u32);
            let count =
                self.run(left, |handle, overlapped| unsafe { ReadFile(handle, pointer, size, null_mut(), overlapped) })?;
            if count > 0 {
                buffer.truncate(count);
                return Ok(buffer);
            }
            sleep(Duration::from_millis(10));
            if clock.elapsed().as_millis() as u32 >= timeout_ms {
                return Ok(Vec::new());
            }
        }
    }
}

pub fn list_epson() -> Vec<UsbPrinter> {
    let mut found = Vec::new();
    unsafe {
        let set = SetupDiGetClassDevsW(&USB_PRINT, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        if set == INVALID_HANDLE_VALUE as HDEVINFO {
            return found;
        }
        for index in 0.. {
            let mut data: SP_DEVICE_INTERFACE_DATA = zeroed();
            data.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(set, null(), &USB_PRINT, index, &mut data) == 0 {
                break;
            }
            let Some(path) = device_path(set, &data).filter(|p| p.to_ascii_lowercase().contains("vid_04b8")) else {
                continue;
            };
            // A busy printer is still listed so the user can see that it was detected.
            let id = UsbPort::open(&path).and_then(|port| port.device_id()).unwrap_or_default();
            found.push(UsbPrinter { path, model: model_of(&id) });
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    found
}

unsafe fn device_path(set: HDEVINFO, data: &SP_DEVICE_INTERFACE_DATA) -> Option<String> {
    let mut needed = 0;
    SetupDiGetDeviceInterfaceDetailW(set, data, null_mut(), 0, &mut needed, null_mut());
    if needed == 0 {
        return None;
    }
    // Whole 32-bit words, because the structure starts with one.
    let mut memory = vec![0u32; needed as usize / 4 + 1];
    memory[0] = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
    if SetupDiGetDeviceInterfaceDetailW(set, data, memory.as_mut_ptr().cast(), needed, &mut needed, null_mut()) == 0 {
        return None;
    }
    let text: Vec<u16> = memory[1..].iter().flat_map(|w| [*w as u16, (*w >> 16) as u16]).take_while(|c| *c != 0).collect();
    Some(String::from_utf16_lossy(&text))
}
