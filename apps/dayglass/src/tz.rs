use std::sync::OnceLock;

use chrono_tz::Tz;

/// The desktop's time zone. `TZ` wins, then the system setting, then UTC.
pub fn local() -> Tz {
    static LOCAL: OnceLock<Tz> = OnceLock::new();
    *LOCAL.get_or_init(|| {
        let from_env = std::env::var("TZ")
            .ok()
            .map(|v| v.trim_start_matches(':').to_string());
        from_env
            .and_then(|n| n.parse().ok())
            .or_else(|| {
                iana_time_zone::get_timezone()
                    .ok()
                    .and_then(|n| n.parse().ok())
            })
            .unwrap_or(Tz::UTC)
    })
}

/// Turns a TZID parameter into a zone. Unknown names fall back to `fallback`.
/// Some servers prefix the IANA name with a path, and Outlook uses Windows zone names.
pub fn resolve(tzid: Option<&str>, fallback: Tz) -> Tz {
    let Some(raw) = tzid else { return fallback };
    let name = raw.trim().trim_matches('"');
    if let Ok(tz) = name.parse() {
        return tz;
    }
    for (i, _) in name.match_indices('/') {
        if let Ok(tz) = name[i + 1..].parse() {
            return tz;
        }
    }
    windows(name)
        .and_then(|n| n.parse().ok())
        .unwrap_or(fallback)
}

fn windows(name: &str) -> Option<&'static str> {
    Some(match name {
        "UTC" | "Coordinated Universal Time" => "UTC",
        "FLE Standard Time" => "Europe/Helsinki",
        "E. Europe Standard Time" => "Europe/Chisinau",
        "GTB Standard Time" => "Europe/Bucharest",
        "W. Europe Standard Time" => "Europe/Berlin",
        "Central Europe Standard Time" => "Europe/Budapest",
        "Central European Standard Time" => "Europe/Warsaw",
        "Romance Standard Time" => "Europe/Paris",
        "GMT Standard Time" => "Europe/London",
        "Greenwich Standard Time" => "Atlantic/Reykjavik",
        "Russian Standard Time" => "Europe/Moscow",
        "Eastern Standard Time" => "America/New_York",
        "Central Standard Time" => "America/Chicago",
        "Mountain Standard Time" => "America/Denver",
        "Pacific Standard Time" => "America/Los_Angeles",
        "China Standard Time" => "Asia/Shanghai",
        "Tokyo Standard Time" => "Asia/Tokyo",
        "India Standard Time" => "Asia/Kolkata",
        "AUS Eastern Standard Time" => "Australia/Sydney",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_resolve() {
        let utc = Tz::UTC;
        assert_eq!(resolve(Some("Europe/Tallinn"), utc), Tz::Europe__Tallinn);
        assert_eq!(
            resolve(Some("\"Europe/Tallinn\""), utc),
            Tz::Europe__Tallinn
        );
        assert_eq!(
            resolve(
                Some("/freeassociation.sourceforge.net/Tzfile/Europe/Riga"),
                utc
            ),
            Tz::Europe__Riga
        );
        assert_eq!(
            resolve(Some("FLE Standard Time"), utc),
            Tz::Europe__Helsinki
        );
        assert_eq!(
            resolve(Some("Mars/Olympus"), Tz::Europe__Tallinn),
            Tz::Europe__Tallinn
        );
        assert_eq!(resolve(None, Tz::Asia__Tokyo), Tz::Asia__Tokyo);
    }
}
