use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub fn time() -> f64 {
    #[cfg(feature = "horloge-essai")]
    if let Some(moment) = fixed() {
        return moment;
    }
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}

#[cfg(feature = "horloge-essai")]
fn fixed() -> Option<f64> {
    let path = std::env::var_os("PKLAB_RELAY_CLOCK")?;
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

pub fn monotonic() -> f64 {
    #[cfg(feature = "horloge-essai")]
    if std::env::var_os("PKLAB_RELAY_MONOTONE").is_some() {
        if let Some(moment) = fixed() {
            return moment;
        }
    }
    static START: OnceLock<Instant> = OnceLock::new();
    1000.0 + START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

pub fn http_date(moment: f64) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let seconds = moment.max(0.0) as i64;
    let (days, rest) = (seconds / 86400, seconds % 86400);
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = (shifted + 2) % 12;
    let year = year_of_era + era * 400 + i64::from(month < 2);
    format!(
        "{}, {day:02} {} {year:04} {:02}:{:02}:{:02} GMT",
        DAYS[(days % 7) as usize],
        MONTHS[month as usize],
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::http_date;

    #[test]
    fn dates_match_the_python_format() {
        assert_eq!(http_date(0.0), "Thu, 01 Jan 1970 00:00:00 GMT");
        assert_eq!(http_date(951_782_399.9), "Mon, 28 Feb 2000 23:59:59 GMT");
        assert_eq!(http_date(951_782_400.0), "Tue, 29 Feb 2000 00:00:00 GMT");
        assert_eq!(http_date(1_798_070_401.0), "Thu, 24 Dec 2026 00:00:01 GMT");
    }
}
