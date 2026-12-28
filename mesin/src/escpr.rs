//! Builds an ESC/P Raster (ESC/P-R) print job, the language Epson L series inkjets speak directly.
//! The command shapes follow the published escpr reference. The printer turns the RGB rows into ink
//! itself, so this program never does colour or halftone work. Borderless simply sends zero margins;
//! whether the printer prints to the edge is up to its firmware.

use crate::clock::{self, Now};
use crate::service::{remote, ENTER_REMOTE, EXIT_REMOTE};
use crate::{Done, Fail};

#[derive(Clone, Copy)]
pub struct Page {
    pub width_mm: f64,
    pub height_mm: f64,
    /// 360, 720, 300 or 600.
    pub dpi: u32,
    /// Zero prints to the edge.
    pub margin_mm: f64,
    /// Media type id (MTID): 0 plain, 19 photo glossy.
    pub media: u8,
    /// Quality id (MQID): 0 draft, 1 normal, 2 high.
    pub quality: u8,
}

impl Page {
    fn dots(&self, mm: f64) -> u32 {
        (mm / 25.4 * self.dpi as f64).ceil() as u32
    }

    fn margin(&self) -> u32 {
        (self.margin_mm / 25.4 * self.dpi as f64).floor() as u32
    }

    /// The printable area in pixels: what the picture has to fill.
    pub fn print_size(&self) -> (u32, u32) {
        (self.dots(self.width_mm) - 2 * self.margin(), self.dots(self.height_mm) - 2 * self.margin())
    }
}

/// Makes a one page job from rows of red, green, blue, alpha. Transparent parts become white paper.
pub fn job(page: &Page, rgba: &[u8]) -> Done<Vec<u8>> {
    job_at(page, rgba, clock::now())
}

pub(crate) fn job_at(page: &Page, rgba: &[u8], now: Now) -> Done<Vec<u8>> {
    let (width, height) = page.print_size();
    if rgba.len() != width as usize * height as usize * 4 {
        return Fail::printer("Ukuran gambar tidak cocok dengan ukuran kertas.");
    }
    let mut out = start(page, now);
    raster(&mut out, b'p', b"sttp", &[]);
    raster(&mut out, b'p', b"setn", &[1]);
    let mut row = Vec::with_capacity(width as usize * 3);
    for (y, line) in rgba.chunks_exact(width as usize * 4).enumerate() {
        row.clear();
        for pixel in line.chunks_exact(4) {
            let alpha = pixel[3] as u32;
            row.extend(pixel[..3].iter().map(|&c| ((c as u32 * alpha + 255 * (255 - alpha) + 127) / 255) as u8));
        }
        let packed = run_length_encode(&row);
        let mut data = vec![0, 0];
        data.extend((y as u16).to_be_bytes());
        data.push(1);
        data.extend((packed.len() as u16).to_be_bytes());
        data.extend(packed);
        raster(&mut out, b'd', b"dsnd", &data);
    }
    raster(&mut out, b'p', b"endp", &[0]);
    raster(&mut out, b'j', b"endj", &[]);
    out.extend(b"\x1B@");
    out.extend([ENTER_REMOTE, &remote("LD", &[0]), &remote("JE", &[0]), EXIT_REMOTE].concat());
    Ok(out)
}

fn start(page: &Page, now: Now) -> Vec<u8> {
    let [year_high, year_low] = now.year.to_be_bytes();
    let clock = [0, year_high, year_low, now.month, now.day, now.hour, now.minute, now.second];
    let mut out = [
        b"\0\0\0\x1B\x01@EJL 1284.4\n@EJL     \n\x1B@",
        ENTER_REMOTE,
        &remote("TI", &clock),
        &remote("JS", &[0, 0, 0, 0]),
        &remote("JH", b"\0\0\0\0\0\0TintaCare"),
        // Platform 2, as the real L3250 driver sends.
        &remote("HD", &[0, 3, 2]),
        // Rear tray.
        &remote("PP", &[0, 1, 0]),
        EXIT_REMOTE,
        b"\x1B(R\x06\0\0ESCPR",
    ]
    .concat();
    raster(&mut out, b'q', b"setq", &[page.media, page.quality, 0, 0, 0, 0, 0, 0, 0]);
    let (width, height) = page.print_size();
    let margin = (page.margin() as u16).to_be_bytes();
    let resolution = match page.dpi {
        720 => 1,
        300 => 2,
        600 => 3,
        _ => 0,
    };
    let sizes = [
        &page.dots(page.width_mm).to_be_bytes()[..],
        &page.dots(page.height_mm).to_be_bytes(),
        &margin,
        &margin,
        &width.to_be_bytes(),
        &height.to_be_bytes(),
        &[resolution, 0],
    ]
    .concat();
    raster(&mut out, b'j', b"setj", &sizes);
    out
}

fn raster(out: &mut Vec<u8>, command: u8, code: &[u8; 4], data: &[u8]) {
    out.extend([0x1B, command]);
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(code);
    out.extend(data);
}

/// Run length coding of whole pixels: below 128 means that many plus one plain pixels follow, from 128
/// up means the next pixel repeats 257 minus that many times.
pub fn run_length_encode(row: &[u8]) -> Vec<u8> {
    let (pixels, _) = row.as_chunks::<3>();
    let mut out = Vec::with_capacity(row.len() / 4);
    let mut i = 0;
    while i < pixels.len() {
        let run = pixels[i..].iter().take(129).take_while(|p| **p == pixels[i]).count();
        if run >= 2 {
            out.push((257 - run) as u8);
            out.extend(pixels[i]);
            i += run;
        } else {
            let plain = (i..pixels.len())
                .take(128)
                .take_while(|&k| pixels.get(k + 1) != Some(&pixels[k]))
                .count();
            out.push((plain - 1) as u8);
            out.extend(pixels[i..i + plain].as_flattened());
            i += plain;
        }
    }
    out
}
