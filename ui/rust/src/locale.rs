use crate::model::Preferences;

pub fn is_chinese(preferences: &Preferences) -> bool {
    preferences.language == "zh_cn"
        || (preferences.language == "system"
            && preferences
                .system_locale
                .to_ascii_lowercase()
                .starts_with("zh"))
}

pub fn bytes(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        return "0 B".to_owned();
    }
    if value < 1024.0 {
        return format!("{} B", value as u64);
    }
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    let mut scaled = value / 1024.0;
    let mut index = 0usize;
    while scaled >= 1024.0 && index + 1 < UNITS.len() {
        scaled /= 1024.0;
        index += 1;
    }
    format!("{scaled:.1} {}", UNITS[index])
}

pub fn bytes_u64(value: u64) -> String {
    if value < 1024 {
        return format!("{value} B");
    }
    bytes(value as f64)
}

pub fn format_rate(value: f64) -> String {
    format!("{}/s", bytes(value))
}

pub fn includes(query: &str, values: &[Option<&str>]) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    values
        .iter()
        .any(|v| v.is_some_and(|s| s.to_lowercase().contains(&needle)))
}

fn format_unix_secs_utc(secs: i64) -> Option<String> {
    if secs < 0 {
        return None;
    }
    let days = secs / 86_400;
    let sod = secs % 86_400;
    let hour = sod / 3600;
    let minute = (sod % 3600) / 60;
    let second = sod % 60;
    // Howard Hinnant civil-from-days algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    Some(format!(
        "{y:04}-{m:02}-{d:02} {hour:02}:{minute:02}:{second:02}"
    ))
}

pub fn timestamp(value: Option<&str>) -> String {
    let Some(raw) = value else {
        return "—".to_owned();
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "—".to_owned();
    }
    if let Ok(numeric) = trimmed.parse::<f64>()
        && numeric.is_finite()
    {
        let secs = if numeric > 1e17 {
            (numeric / 1e9) as i64
        } else if numeric > 1e14 {
            (numeric / 1e6) as i64
        } else if numeric > 1e11 {
            (numeric / 1e3) as i64
        } else {
            numeric as i64
        };
        if let Some(formatted) = format_unix_secs_utc(secs) {
            return formatted;
        }
    }
    if let Some((date, rest)) = trimmed.split_once('T') {
        let time_part = rest
            .trim_end_matches('Z')
            .split(['.', '+', '-'])
            .next()
            .unwrap_or(rest);
        if !date.is_empty() && !time_part.is_empty() {
            return format!("{date} {time_part}");
        }
    }
    trimmed.to_owned()
}
