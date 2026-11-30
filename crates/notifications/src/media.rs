use gtk::{gio, glib, prelude::*};
use std::{collections::HashMap, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaPlayer {
    pub bus_name: String,
    pub label: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub status: String,
    pub art_path: Option<PathBuf>,
    pub position_us: i64,
    pub length_us: i64,
    pub can_next: bool,
    pub can_prev: bool,
}

pub fn format_duration_us(us: i64) -> String {
    let secs = (us / 1_000_000).max(0);
    format!("{}:{:02}", secs / 60, secs % 60)
}

pub async fn list_players() -> Vec<MediaPlayer> {
    let Ok(conn) = gio::bus_get_future(gio::BusType::Session).await else {
        return Vec::new();
    };
    let Ok(reply) = conn
        .call_future(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "ListNames",
            None,
            None,
            gio::DBusCallFlags::NONE,
            1000,
        )
        .await
    else {
        return Vec::new();
    };
    let Some((names,)) = reply.get::<(Vec<String>,)>() else {
        return Vec::new();
    };

    let mut players = Vec::new();
    for name in names
        .into_iter()
        .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
        .take(16)
    {
        let Ok(props_reply) = conn
            .call_future(
                Some(&name),
                "/org/mpris/MediaPlayer2",
                "org.freedesktop.DBus.Properties",
                "GetAll",
                Some(&("org.mpris.MediaPlayer2.Player",).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                1000,
            )
            .await
        else {
            continue;
        };
        let Some((props,)) = props_reply.get::<(HashMap<String, glib::Variant>,)>() else {
            continue;
        };
        let status = props
            .get("PlaybackStatus")
            .and_then(|v| v.str())
            .unwrap_or("Stopped")
            .to_string();
        let meta = props
            .get("Metadata")
            .and_then(|v| v.get::<HashMap<String, glib::Variant>>())
            .unwrap_or_default();
        let title = meta
            .get("xesam:title")
            .and_then(|v| v.str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() && status == "Stopped" {
            continue;
        }
        let artist = meta
            .get("xesam:artist")
            .and_then(|v| v.get::<Vec<String>>())
            .map(|a| a.join(", "))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unknown artist".into());
        let album = meta
            .get("xesam:album")
            .and_then(|v| v.str())
            .unwrap_or("")
            .trim()
            .to_string();
        let art_path = meta
            .get("mpris:artUrl")
            .and_then(|v| v.str())
            .and_then(|u| u.strip_prefix("file://"))
            .map(PathBuf::from)
            .filter(|p| p.is_file());
        let length_us = meta
            .get("mpris:length")
            .and_then(|v| v.get::<i64>().or_else(|| v.get::<u64>().map(|u| u as i64)))
            .unwrap_or(0);
        let position_us = props
            .get("Position")
            .and_then(|v| v.get::<i64>())
            .unwrap_or(0);
        let label = name
            .strip_prefix("org.mpris.MediaPlayer2.")
            .unwrap_or(&name)
            .split('.')
            .next()
            .unwrap_or(&name)
            .to_string();

        players.push(MediaPlayer {
            bus_name: name,
            label,
            title: if title.is_empty() { "Untitled".into() } else { title },
            artist,
            album,
            status,
            art_path,
            position_us,
            length_us,
            can_next: props.get("CanGoNext").and_then(|v| v.get::<bool>()).unwrap_or(true),
            can_prev: props.get("CanGoPrevious").and_then(|v| v.get::<bool>()).unwrap_or(true),
        });
    }
    players.sort_by(|a, b| {
        let rank = |s: &str| match s {
            "Playing" => 0,
            "Paused" => 1,
            _ => 2,
        };
        rank(&a.status).cmp(&rank(&b.status))
    });
    players
}

pub async fn invoke(bus_name: &str, method: &str) -> Result<(), String> {
    let conn = gio::bus_get_future(gio::BusType::Session)
        .await
        .map_err(|e| e.to_string())?;
    conn.call_future(
        Some(bus_name),
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
        method,
        None,
        None,
        gio::DBusCallFlags::NONE,
        1500,
    )
    .await
    .map_err(|e| format!("MPRIS {method} failed: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_microsecond_durations() {
        assert_eq!(format_duration_us(0), "0:00");
        assert_eq!(format_duration_us(125_000_000), "2:05");
    }
}
