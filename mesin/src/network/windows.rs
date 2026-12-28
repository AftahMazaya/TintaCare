use super::{parse_host, NetworkPrinter};
use crate::profile::model_number;
use crate::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ,
};

const DEVICES: &str = r"SYSTEM\CurrentControlSet\Enum\SWD\DAFWSDProvider";
pub fn find() -> Vec<NetworkPrinter> {
    let mut found: Vec<NetworkPrinter> = Vec::new();
    let mut key: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(DEVICES).as_ptr(), 0, KEY_READ, &mut key) } != 0 {
        return found;
    }
    for index in 0.. {
        let mut name = [0u16; 256];
        let mut size = name.len() as u32;
        let code = unsafe {
            RegEnumKeyExW(key, index, name.as_mut_ptr(), &mut size, null(), null_mut(), null_mut(), null_mut())
        };
        if code != 0 {
            break;
        }
        let device = String::from_utf16_lossy(&name[..size as usize]);
        let printer = value(key, &device, "FriendlyName").filter(|n| model_number(n).is_some());
        let host = value(key, &device, "LocationInformation").and_then(|l| parse_host(&l));
        if let (Some(name), Some(host)) = (printer, host) {
            if !found.iter().any(|p| p.host == host) {
                found.push(NetworkPrinter { name, host });
            }
        }
    }
    unsafe { RegCloseKey(key) };
    found
}

fn value(key: HKEY, device: &str, name: &str) -> Option<String> {
    let mut buffer = [0u16; 512];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    let code = unsafe {
        RegGetValueW(
            key,
            wide(device).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let text = String::from_utf16_lossy(&buffer[..(size as usize / 2).min(buffer.len())]);
    (code == 0).then(|| text.trim_end_matches('\0').to_string())
}
