//! Human-readable times: "in 2h 15m (today 14:00)".

use jiff::Timestamp;
use jiff::tz::TimeZone;

/// Seconds since the Unix epoch for an API timestamp such as `2026-12-12T14:00:00.000000Z`.
pub fn parse(s: &str) -> Option<i64> {
    s.parse::<Timestamp>().ok().map(Timestamp::as_second)
}

pub fn now() -> i64 {
    Timestamp::now().as_second()
}

/// A length of time, rounded to its two largest units: "45m", "3h 20m", "2d 5h".
pub fn duration(secs: i64) -> String {
    let secs = secs.max(0);
    let (d, h, m) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    match (d, h, m) {
        (0, 0, 0) => "under a minute".into(),
        (0, 0, m) => format!("{m}m"),
        (0, h, 0) => format!("{h}h"),
        (0, h, m) => format!("{h}h {m}m"),
        (d, 0, _) => format!("{d}d"),
        (d, h, _) => format!("{d}d {h}h"),
    }
}

/// A wall-clock time in the local time zone, as short as stays unambiguous:
/// "today 14:00", "tomorrow 09:00", "Thu 14:00", "Thu 18 Dec 14:00", "Thu 18 Dec 2027 14:00".
pub fn clock(at: i64) -> String {
    clock_in(at, now(), &TimeZone::system())
}

fn clock_in(at: i64, now: i64, tz: &TimeZone) -> String {
    let (Ok(at), Ok(now)) = (Timestamp::from_second(at), Timestamp::from_second(now)) else {
        return "?".into();
    };
    let (at, now) = (at.to_zoned_datetime(tz.clone()), now.to_zoned_datetime(tz.clone()));
    let (day, today) = (at.date(), now.date());
    let time = at.strftime("%H:%M");
    if day == today {
        format!("today {time}")
    } else if today.tomorrow().is_ok_and(|t| t == day) {
        format!("tomorrow {time}")
    } else if day > today && (day.duration_since(today).as_secs() / 86_400) < 7 {
        format!("{} {time}", at.strftime("%a"))
    } else if day.year() == today.year() {
        format!("{} {time}", at.strftime("%a %-d %b"))
    } else {
        format!("{} {time}", at.strftime("%a %-d %b %Y"))
    }
}

/// "in 2h 15m (today 14:00)", or "now" for a time that has already come.
pub fn from_now(at: i64) -> String {
    let now = now();
    if at <= now {
        "now".into()
    } else {
        format!("in {} ({})", duration(at - now), clock(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(duration(-5), "under a minute");
        assert_eq!(duration(59), "under a minute");
        assert_eq!(duration(45 * 60), "45m");
        assert_eq!(duration(3 * 3600), "3h");
        assert_eq!(duration(3 * 3600 + 20 * 60 + 10), "3h 20m");
        assert_eq!(duration(2 * 86_400 + 5 * 3600 + 59 * 60), "2d 5h");
        assert_eq!(duration(9 * 86_400 + 30 * 60), "9d");
    }

    #[test]
    fn clocks() {
        let tz = TimeZone::UTC;
        let now = parse("2026-12-12T10:30:00Z").unwrap(); // a Saturday
        let c = |s: &str| clock_in(parse(s).unwrap(), now, &tz);
        assert_eq!(c("2026-12-12T14:00:00.000000Z"), "today 14:00");
        assert_eq!(c("2026-12-13T09:00:00Z"), "tomorrow 09:00");
        assert_eq!(c("2026-12-17T09:00:00Z"), "Thu 09:00");
        assert_eq!(c("2026-12-24T09:00:00Z"), "Thu 24 Dec 09:00");
        assert_eq!(c("2027-01-02T09:00:00Z"), "Sat 2 Jan 2027 09:00");
    }
}
