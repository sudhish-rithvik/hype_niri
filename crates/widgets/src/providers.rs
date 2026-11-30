use crate::config::WeatherConfig;
use std::{fs, path::PathBuf, process::Command, time::Duration};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WeatherState {
    Unconfigured,
    Unavailable(String),
    Ready { condition: String, temp: String, location: String },
}

pub fn fetch_weather(cfg: &WeatherConfig) -> WeatherState {
    match cfg.provider.as_str() {
        "none" | "" => WeatherState::Unconfigured,
        "wttr" => {
            let Some(loc) = cfg.location.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                return WeatherState::Unconfigured;
            };
            let url = format!("https://wttr.in/{loc}?format=%C|%t|%l");
            let client = match reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(4))
                .build()
            {
                Ok(c) => c,
                Err(e) => return WeatherState::Unavailable(e.to_string()),
            };
            let Ok(resp) = client.get(url).send() else {
                return WeatherState::Unavailable("Weather offline".into());
            };
            let Ok(text) = resp.text() else {
                return WeatherState::Unavailable("Invalid weather response".into());
            };
            parse_wttr_line(&text).unwrap_or_else(|| WeatherState::Unavailable("Unavailable".into()))
        }
        "open-meteo" => {
            let (Some(lat), Some(lon)) = (cfg.latitude, cfg.longitude) else {
                return WeatherState::Unconfigured;
            };
            let url = format!(
                "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code"
            );
            let Ok(client) = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(4))
                .build()
            else {
                return WeatherState::Unavailable("Client error".into());
            };
            let Ok(resp) = client.get(url).send() else {
                return WeatherState::Unavailable("Weather offline".into());
            };
            let Ok(text) = resp.text() else {
                return WeatherState::Unavailable("Weather offline".into());
            };
            let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
                return WeatherState::Unavailable("Invalid JSON".into());
            };
            let temp = json
                .pointer("/current/temperature_2m")
                .and_then(|v| v.as_f64())
                .map(|t| format!("{t:.0}°C"))
                .unwrap_or_else(|| "--".into());
            let code = json
                .pointer("/current/weather_code")
                .and_then(|v| v.as_i64())
                .unwrap_or(-1);
            let cond = match code {
                0 => "Clear",
                1..=3 => "Partly cloudy",
                45 | 48 => "Fog",
                51..=67 | 80..=82 => "Rain",
                71..=77 => "Snow",
                95..=99 => "Thunderstorm",
                _ => "Cloudy",
            };
            WeatherState::Ready {
                condition: cond.into(),
                temp,
                location: cfg.location.clone().unwrap_or_else(|| format!("{lat:.2}, {lon:.2}")),
            }
        }
        other => WeatherState::Unavailable(format!("Unknown provider: {other}")),
    }
}

pub fn parse_wttr_line(text: &str) -> Option<WeatherState> {
    let parts: Vec<&str> = text.trim().split('|').collect();
    if parts.len() < 3 || parts[0].is_empty() || parts[1].is_empty() {
        return None;
    }
    Some(WeatherState::Ready {
        condition: parts[0].trim().to_string(),
        temp: parts[1].trim().trim_start_matches('+').to_string(),
        location: parts[2].split(',').next().unwrap_or("").trim().to_string(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarItem {
    pub summary: String,
    pub time: String,
    pub is_reminder: bool,
}

pub fn parse_ics_events(ics: &str) -> Vec<CalendarItem> {
    let mut items = Vec::new();
    let mut in_block = false;
    let mut is_todo = false;
    let mut summary = None;
    let mut dtstart = None;

    for raw in ics.lines() {
        let line = raw.trim();
        if line == "BEGIN:VEVENT" || line == "BEGIN:VTODO" {
            in_block = true;
            is_todo = line == "BEGIN:VTODO";
            summary = None;
            dtstart = None;
        } else if (line == "END:VEVENT" || line == "END:VTODO") && in_block {
            if let Some(sum) = summary.take() {
                items.push(CalendarItem {
                    summary: sum,
                    time: dtstart.take().unwrap_or_default(),
                    is_reminder: is_todo,
                });
            }
            in_block = false;
        } else if in_block {
            if let Some(val) = line.strip_prefix("SUMMARY:") {
                summary = Some(val.trim().to_string());
            } else if let Some((_, val)) = line.split_once("DTSTART")
                && let Some((_, ts)) = val.split_once(':')
            {
                dtstart = Some(format_ics_time(ts.trim()));
            }
        }
    }
    items
}

fn format_ics_time(ts: &str) -> String {
    // e.g. 20261130T143000 -> 14:30
    if let Some((_, time)) = ts.split_once('T')
        && time.len() >= 4
    {
        return format!("{}:{}", &time[0..2], &time[2..4]);
    }
    ts.to_string()
}

pub fn read_local_calendar() -> Vec<CalendarItem> {
    let mut results = Vec::new();
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let cfg_ics = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join("pixel-niri/calendar.ics");
    if let Ok(text) = fs::read_to_string(cfg_ics) {
        results.extend(parse_ics_events(&text));
    }

    // Also check Evolution Data Server local calendars if present.
    let evo_dir = home.join(".local/share/evolution/calendar");
    if let Ok(entries) = fs::read_dir(evo_dir) {
        for entry in entries.flatten().take(4) {
            let ics = entry.path().join("calendar.ics");
            if let Ok(text) = fs::read_to_string(ics) {
                results.extend(parse_ics_events(&text));
            }
        }
    }

    if results.is_empty()
        && let Ok(out) = Command::new("khal").args(["list", "--format", "{start-time} {title}", "today", "2d"]).output()
        && out.status.success()
    {
        for line in String::from_utf8_lossy(&out.stdout).lines().take(3) {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                results.push(CalendarItem {
                    summary: trimmed.to_string(),
                    time: String::new(),
                    is_reminder: false,
                });
            }
        }
    }

    results.truncate(3);
    results
}

pub fn read_next_alarm() -> Option<String> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let path = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join("pixel-niri/alarms.json");
    let bytes = fs::read(path).ok()?;
    let val: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    val.as_array()?
        .iter()
        .find(|a| a.get("enabled").and_then(|e| e.as_bool()) != Some(false))
        .and_then(|a| a.get("time").and_then(|t| t.as_str()))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unconfigured_weather_never_invents_data() {
        let cfg = WeatherConfig::default();
        assert_eq!(fetch_weather(&cfg), WeatherState::Unconfigured);
    }

    #[test]
    fn parses_ics_events_and_reminders() {
        let ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:Design Review\nDTSTART:20261130T150000\nEND:VEVENT\nBEGIN:VTODO\nSUMMARY:Buy coffee\nEND:VTODO\nEND:VCALENDAR";
        let items = parse_ics_events(ics);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].summary, "Design Review");
        assert_eq!(items[0].time, "15:00");
        assert!(!items[0].is_reminder);
        assert!(items[1].is_reminder);
    }
}
