//! What the printer remembers about its own use. Names and addresses come from the
//! "Printer information check" table of Epson's adjustment program.

use crate::control::Control;
use crate::Done;

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"];

pub struct History {
    pub first_print: Option<Date>,
    pub manual_cleanings: u32,
    pub automatic_cleanings: u32,
    pub power_flushes: u32,
    /// Codes of past fatal errors, for example "P 1F". Empty when none was recorded.
    pub errors: Vec<String>,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Date {
    pub year: u32,
    pub month: u32,
    pub day: u32,
}

impl Date {
    pub fn describe(&self) -> String {
        format!("{} {} {}", self.day, MONTHS[self.month as usize - 1], self.year)
    }
}

impl History {
    pub fn read(control: &mut Control) -> Done<History> {
        let mut errors = Vec::new();
        for (source, address, length) in [("P", 0x0120, 2), ("S", 0x0727, 1), ("SYS", 0x07F4, 2)] {
            for i in 0..5 {
                let code = control.number(address + i * length, length)?;
                if code != 0 {
                    errors.push(format!("{source} {code:02X}"));
                }
            }
        }
        Ok(History {
            first_print: parse_date(control.number(0x000A, 2)?),
            automatic_cleanings: control.number(0x0059, 1)?,
            manual_cleanings: control.number(0x005A, 1)?,
            power_flushes: control.number(0x005B, 1)?,
            errors,
        })
    }

    pub fn describe_errors(&self) -> String {
        if self.errors.is_empty() { "Tidak ada".into() } else { self.errors.join(", ") }
    }
}

/// Seven bits of year since 2000, four bits of month, five bits of day.
pub fn parse_date(packed: u32) -> Option<Date> {
    let date = Date { year: 2000 + (packed >> 9), month: packed >> 5 & 0x0F, day: packed & 0x1F };
    let leap = date.year % 4 == 0 && (date.year % 100 != 0 || date.year % 400 == 0);
    let days = match date.month {
        2 => 28 + leap as u32,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (packed != 0 && packed != 0xFFFF && (1..=days).contains(&date.day)).then_some(date)
}
