//! Thoi gian viet bang chu cho nguoi doc.

use chrono::{DateTime, Datelike, Local, TimeZone};

fn local(ms: i64) -> DateTime<Local> {
    Local.timestamp_millis_opt(ms).single().unwrap_or_else(Local::now)
}

pub fn ago(ms: i64) -> String {
    describe(local(ms), Local::now())
}

fn describe(then: DateTime<Local>, now: DateTime<Local>) -> String {
    let minutes = (now - then).num_minutes();
    if minutes < 1 {
        return "vừa xong".into();
    }
    if minutes < 60 {
        return format!("{minutes} phút trước");
    }
    let time = then.format("%H:%M");
    match (now.date_naive() - then.date_naive()).num_days() {
        0 => time.to_string(),
        1 => format!("Hôm qua {time}"),
        _ if then.year() == now.year() => format!("{}/{} {time}", then.day(), then.month()),
        _ => format!("{}/{}/{} {time}", then.day(), then.month(), then.year()),
    }
}

/// Ngay gio day du, dung de tim anh theo ngay: "24/12/2026 21:05".
pub fn day(ms: i64) -> String {
    let t = local(ms);
    format!("{}/{}/{} {}", t.day(), t.month(), t.year(), t.format("%H:%M"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noi_thoi_gian_theo_khoang_cach() {
        let at = |d, h, m| Local.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap();
        let now = at(24, 21, 30);
        for (then, text) in [
            (at(24, 21, 30), "vừa xong"),
            (at(24, 21, 5), "25 phút trước"),
            (at(24, 8, 7), "08:07"),
            (at(23, 23, 50), "Hôm qua 23:50"),
            (at(2, 9, 0), "2/12 09:00"),
        ] {
            assert_eq!(describe(then, now), text);
        }
        let old = Local.with_ymd_and_hms(2025, 3, 4, 9, 0, 0).unwrap();
        assert_eq!(describe(old, now), "4/3/2025 09:00");
        assert_eq!(day(old.timestamp_millis()), "4/3/2025 09:00");
    }
}
