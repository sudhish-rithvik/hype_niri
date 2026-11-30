use serde::Deserialize;
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct NiriWindow {
    pub id: u64,
    pub app_id: Option<String>,
    pub title: Option<String>,
    #[serde(default)]
    pub is_focused: bool,
}

#[derive(Deserialize)]
struct OkReply {
    #[serde(rename = "Ok")]
    ok: Option<OkKind>,
}

#[derive(Deserialize)]
enum OkKind {
    Windows(Vec<NiriWindow>),
}

pub fn parse_windows_reply(line: &str) -> Option<Vec<NiriWindow>> {
    let parsed: OkReply = serde_json::from_str(line).ok()?;
    match parsed.ok? {
        OkKind::Windows(windows) => Some(windows),
    }
}

pub fn fetch_windows() -> Vec<NiriWindow> {
    let Some(socket_path) = std::env::var_os("NIRI_SOCKET") else {
        return Vec::new();
    };
    let Ok(mut stream) = UnixStream::connect(socket_path) else {
        return Vec::new();
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    if stream.write_all(b"\"Windows\"\n").is_err() {
        return Vec::new();
    }
    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    if reader.read_line(&mut line).is_err() {
        return Vec::new();
    }
    parse_windows_reply(&line).unwrap_or_default()
}

pub fn focus_window(id: u64) {
    let Some(socket_path) = std::env::var_os("NIRI_SOCKET") else {
        return;
    };
    let Ok(mut stream) = UnixStream::connect(socket_path) else {
        return;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let payload = format!("{{\"Action\":{{\"FocusWindow\":{{\"id\":{id}}}}}}}\n");
    let _ = stream.write_all(payload.as_bytes());
}

pub fn spawn_event_listener(on_change: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let Some(socket_path) = std::env::var_os("NIRI_SOCKET") else {
            return;
        };
        let Ok(mut stream) = UnixStream::connect(socket_path) else {
            return;
        };
        if stream.write_all(b"\"EventStream\"\n").is_err() {
            return;
        }
        let reader = BufReader::new(stream);
        for line in reader.lines().map_while(Result::ok) {
            if line.contains("Window") {
                on_change();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_niri_windows_reply() {
        let json = r#"{"Ok":{"Windows":[{"id":7,"title":"Terminal","app_id":"Alacritty","is_focused":true}]}}"#;
        let windows = parse_windows_reply(json).unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].id, 7);
        assert_eq!(windows[0].app_id.as_deref(), Some("Alacritty"));
        assert!(windows[0].is_focused);
    }
}
