// Copyright 2026 held by the developer, SungJo Kim (sjkim@whatap.io)
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

//! Display formatting.

use std::time::SystemTime;

use mpp_sys::LocalTime;

use crate::i18n::{lang, Lang};

/// Decimal units like Finder: 4 KB, 18 MB.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1000.0 && u < UNITS.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if v < 10.0 {
        format!("{v:.1} {}", UNITS[u])
    } else {
        format!("{v:.0} {}", UNITS[u])
    }
}

/// Width of the list's date column in the current language.
pub fn date_width() -> usize {
    date_width_for(lang())
}

fn date_width_for(l: Lang) -> usize {
    match l {
        Lang::En | Lang::Ko | Lang::Ja | Lang::Zh => 11,
    }
}

/// Short date for the list: time of day this year, the year otherwise.
/// en (US order, 24-hour) "12/20 22:20" / "12/20/2025"; ko, ja, zh "12-20 22:20" / "2025-12-20".
pub fn modified(t: Option<SystemTime>) -> String {
    let Some(lt) = t.and_then(mpp_sys::local_time) else {
        return String::new();
    };
    let this_year = mpp_sys::local_time(SystemTime::now()).map(|n| n.year);
    short_date(&lt, Some(lt.year) == this_year, lang())
}

/// True when `t` is in an earlier (or later) year than now: the list then
/// shows the year instead of the time, in a slightly quieter color.
pub fn other_year(t: Option<SystemTime>) -> bool {
    let Some(lt) = t.and_then(mpp_sys::local_time) else {
        return false;
    };
    mpp_sys::local_time(SystemTime::now()).is_some_and(|n| n.year != lt.year)
}

/// How long ago, compact: the two largest units of y, mo, d, h, m, s
/// (`2y3mo`, `5d4h`, `3m20s`, `0s`). A time in the future gets a `+`.
pub fn age(t: Option<SystemTime>) -> String {
    let Some(t) = t else { return String::new() };
    match SystemTime::now().duration_since(t) {
        Ok(d) => age_secs(d.as_secs()),
        Err(e) => format!("+{}", age_secs(e.duration().as_secs())),
    }
}

fn age_secs(mut s: u64) -> String {
    const UNITS: [(&str, u64); 6] = [("y", 365 * 86_400), ("mo", 30 * 86_400), ("d", 86_400), ("h", 3_600), ("m", 60), ("s", 1)];
    let mut out = String::new();
    let mut parts = 0;
    for (name, len) in UNITS {
        let n = s / len;
        // After the first unit, the next one is shown even when 0 (`1h0m`)
        // so the precision does not jump around.
        if n > 0 || parts == 1 {
            out += &format!("{n}{name}");
            s %= len;
            parts += 1;
            if parts == 2 {
                break;
            }
        }
    }
    if out.is_empty() {
        out = "0s".into();
    }
    out
}

/// Full date and time for the info line.
pub fn full_time(t: Option<SystemTime>) -> String {
    t.and_then(mpp_sys::local_time).map(|lt| long_date(&lt, lang())).unwrap_or_default()
}

fn short_date(t: &LocalTime, this_year: bool, l: Lang) -> String {
    let (y, mo, d, h, mi) = (t.year, t.month, t.day, t.hour, t.minute);
    // English uses slashes (US month/day order); Korean, Japanese and
    // Chinese use ISO-style dashes.
    match (l, this_year) {
        (Lang::En, true) => format!("{mo:02}/{d:02} {h:02}:{mi:02}"),
        (Lang::En, false) => format!("{mo:02}/{d:02}/{y}"),
        (_, true) => format!("{mo:02}-{d:02} {h:02}:{mi:02}"),
        (_, false) => format!("{y}-{mo:02}-{d:02}"),
    }
}

/// The info line: to the millisecond. en `Dec 20, 2026 22:20:05.123`,
/// ko / ja / zh `2026-12-20 22:20:05.123`.
fn long_date(t: &LocalTime, l: Lang) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (y, mo, d, h, mi, s, ms) = (t.year, t.month, t.day, t.hour, t.minute, t.second, t.millis);
    match l {
        Lang::En => format!("{} {d:02}, {y} {h:02}:{mi:02}:{s:02}.{ms:03}", MONTHS[(mo.clamp(1, 12) - 1) as usize]),
        _ => format!("{y}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}.{ms:03}"),
    }
}

/// Exact byte count with thousands separators: "462,341".
pub fn bytes(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_bytes() {
        assert_eq!(bytes(0), "0");
        assert_eq!(bytes(999), "999");
        assert_eq!(bytes(1000), "1,000");
        assert_eq!(bytes(462_341), "462,341");
        assert_eq!(bytes(1_234_567_890), "1,234,567,890");
    }

    #[test]
    fn sizes() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(4_000), "4.0 KB");
        assert_eq!(size(18_000_000), "18 MB");
        assert_eq!(size(42_000_000), "42 MB");
        assert_eq!(size(1_500_000_000), "1.5 GB");
    }

    fn at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> LocalTime {
        LocalTime { year, month, day, hour, minute, second: 5, millis: 7 }
    }

    #[test]
    fn dates_per_language() {
        let pm = at(2026, 12, 20, 22, 20);
        let am = at(2026, 1, 5, 9, 5);
        let midnight = at(2026, 1, 5, 0, 7);
        let noon = at(2026, 1, 5, 12, 0);
        // English: US month/day order, 24-hour clock (narrow column).
        assert_eq!(short_date(&pm, true, Lang::En), "12/20 22:20");
        assert_eq!(short_date(&am, true, Lang::En), "01/05 09:05");
        assert_eq!(short_date(&midnight, true, Lang::En), "01/05 00:07");
        assert_eq!(short_date(&noon, true, Lang::En), "01/05 12:00");
        assert_eq!(short_date(&pm, false, Lang::En), "12/20/2026");
        assert_eq!(long_date(&pm, Lang::En), "Dec 20, 2026 22:20:05.007");
        assert_eq!(long_date(&am, Lang::En), "Jan 05, 2026 09:05:05.007");
        assert_eq!(short_date(&pm, true, Lang::Ko), "12-20 22:20");
        assert_eq!(short_date(&pm, false, Lang::Ko), "2026-12-20");
        assert_eq!(long_date(&pm, Lang::Ko), "2026-12-20 22:20:05.007");
        assert_eq!(short_date(&pm, true, Lang::Ja), "12-20 22:20");
        assert_eq!(short_date(&pm, false, Lang::Ja), "2026-12-20");
        assert_eq!(long_date(&pm, Lang::Ja), "2026-12-20 22:20:05.007");
        assert_eq!(short_date(&pm, true, Lang::Zh), "12-20 22:20");
        assert_eq!(short_date(&pm, false, Lang::Zh), "2026-12-20");
        assert_eq!(long_date(&pm, Lang::Zh), "2026-12-20 22:20:05.007");
    }

    #[test]
    fn short_dates_fit_the_column() {
        for l in Lang::ALL {
            for t in [at(2026, 12, 20, 22, 20), at(2026, 1, 5, 9, 5)] {
                for this_year in [true, false] {
                    let s = short_date(&t, this_year, l);
                    assert!(s.len() <= date_width_for(l), "{l:?} {s}");
                }
            }
        }
    }

    #[test]
    fn ages_are_compact() {
        assert_eq!(age_secs(0), "0s");
        assert_eq!(age_secs(42), "42s");
        assert_eq!(age_secs(200), "3m20s");
        assert_eq!(age_secs(3_600), "1h0m");
        assert_eq!(age_secs(5 * 86_400 + 4 * 3_600 + 59), "5d4h");
        assert_eq!(age_secs(40 * 86_400), "1mo10d");
        assert_eq!(age_secs(2 * 365 * 86_400 + 95 * 86_400), "2y3mo");
        assert_eq!(age_secs(99 * 365 * 86_400 + 11 * 30 * 86_400), "99y11mo");
        // Fits the 11-cell date column even for absurd ages.
        assert!(age_secs(9_999 * 365 * 86_400 + 11 * 30 * 86_400).len() <= 11);
    }
}
