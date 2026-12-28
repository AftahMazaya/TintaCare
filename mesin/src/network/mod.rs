//! Epson L printers that the operating system already found on the network.

use std::net::Ipv4Addr;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::find;

#[cfg(unix)]
pub fn find() -> Vec<NetworkPrinter> {
    let mut found: Vec<NetworkPrinter> = Vec::new();
    for (name, address) in crate::spool::unix::queues() {
        let host = address.split_once("://").and_then(|(_, rest)| parse_host(rest));
        let known = |h: &String| found.iter().any(|p| p.host == *h);
        if let Some(host) = host.filter(|h| h.parse::<Ipv4Addr>().is_ok() && !known(h)) {
            found.push(NetworkPrinter { name, host });
        }
    }
    found
}

#[derive(Clone, PartialEq, Debug)]
pub struct NetworkPrinter {
    pub name: String,
    pub host: String,
}
/// Accepts a bare address or a complete link. Returns nothing when it holds no usable address.
pub fn parse_host(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = match text.split_once("://") {
        Some((scheme, rest)) if ["http", "https"].contains(&scheme.to_ascii_lowercase().as_str()) => rest,
        Some(_) => return None,
        None => text,
    };
    let place = rest.split(['/', '?', '#']).next()?;
    let host = match place.split_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok() => host,
        Some(_) => return None,
        None => place,
    };
    let host = host.to_ascii_lowercase();
    if host.parse::<Ipv4Addr>().is_ok() {
        return Some(host);
    }
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    // A name that ends in digits only is a mistyped address, not a name.
    let named = host.rsplit('.').next()?.bytes().any(|b| !b.is_ascii_digit());
    (host.len() <= 253 && named && host.split('.').all(label)).then_some(host)
}
