use chrono::{Datelike, Local, Timelike};

/// Local wall clock time.
#[derive(Clone, Copy)]
pub struct Now {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub milli: u16,
}

pub fn now() -> Now {
    let t = Local::now();
    Now {
        year: t.year() as u16,
        month: t.month() as u8,
        day: t.day() as u8,
        hour: t.hour() as u8,
        minute: t.minute() as u8,
        second: t.second() as u8,
        // A leap second counts past 999.
        milli: t.timestamp_subsec_millis().min(999) as u16,
    }
}

impl Now {
    /// For file names: sorts by time and is unique to the millisecond.
    pub fn stamp(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}-{:03}",
            self.year, self.month, self.day, self.hour, self.minute, self.second, self.milli
        )
    }

    pub fn hour_minute(&self) -> String {
        format!("{:02}.{:02}", self.hour, self.minute)
    }
}
