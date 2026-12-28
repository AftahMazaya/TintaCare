//! The print queue of the operating system.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{usb_queue, waiting};

#[cfg(any(unix, feature = "periksa-nusb"))]
#[cfg_attr(windows, allow(dead_code))]
pub(crate) mod unix;
#[cfg(unix)]
pub use unix::{usb_queue, waiting};