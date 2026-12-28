//! Decides which files of the printer's web pages may be kept on this computer. Only pictures and
//! styles qualify. Pages carry live status and settings, so they always come from the printer.

const ROOT: &str = "/PRESENTATION/";

/// A name that is safe on disk, or nothing when the file must come from the printer.
/// `place` is the part of the address from the first slash after the host.
pub fn name_of(place: &str) -> Option<String> {
    let path = without_clock(place).to_ascii_uppercase();
    let rest = path.strip_prefix(ROOT)?;
    let (stem, kind) = rest.rsplit_once('.')?;
    let part = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    (matches!(kind, "PNG" | "GIF" | "JPG" | "CSS") && stem.split('/').all(part) && path.len() < 200)
        .then(|| path[1..].replace('/', "-"))
}

pub fn type_of(name: &str) -> &'static str {
    match name.rsplit('.').next() {
        Some("CSS") => "text/css",
        Some("GIF") => "image/gif",
        Some("JPG") => "image/jpeg",
        _ => "image/png",
    }
}

/// The pages add the time to an address to defeat caching: "PC.CSS&tm=123" or "STYLE.CSS?tm=123".
fn without_clock(place: &str) -> &str {
    match place.rfind("tm=") {
        Some(at) if at > 0 && place[at + 3..].bytes().all(|b| b.is_ascii_digit()) => {
            place[..at].strip_suffix(['?', '&']).unwrap_or(place)
        }
        _ => place,
    }
}
