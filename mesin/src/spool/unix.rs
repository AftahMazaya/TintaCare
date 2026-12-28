//! The CUPS print queue of the USB printer.

use crate::{Done, Fail};
use std::process::Command;

/// Every queue with the address of its printer.
pub(crate) fn queues() -> Vec<(String, String)> {
    parse_queues(&lpstat(&["-v"]).unwrap_or_default())
}

pub(crate) fn parse_queues(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| line.strip_prefix("device for ")?.split_once(": "))
        .map(|(name, address)| (name.to_string(), address.to_string()))
        .collect()
}

/// The name of the queue that prints to this model over USB.
pub fn usb_queue(model: &str) -> Done<String> {
    let found = queues().into_iter().find(|(_, address)| address.starts_with("usb:") && address.contains(model));
    match found {
        Some((name, _)) => Ok(name),
        None => Fail::printer(format!("Printer {model} untuk USB belum ditambahkan di setelan printer sistem.")),
    }
}

/// How many documents wait in the queue, including the one being printed.
pub fn waiting(queue: &str) -> Option<u32> {
    Some(lpstat(&["-o", queue])?.lines().filter(|l| !l.trim().is_empty()).count() as u32)
}

fn lpstat(arguments: &[&str]) -> Option<String> {
    let done = Command::new("lpstat").args(arguments).env("LC_ALL", "C").output().ok()?;
    done.status.success().then(|| String::from_utf8_lossy(&done.stdout).into_owned())
}