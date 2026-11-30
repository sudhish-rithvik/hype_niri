use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::PathBuf, process::Command};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationAction {
    pub key: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationItem {
    pub id: u32,
    pub app_name: String,
    pub app_icon: String,
    pub summary: String,
    pub body: String,
    pub urgency: String,
    pub timestamp: String,
    pub actions: Vec<NotificationAction>,
}

fn unwrap_mako_val(val: &serde_json::Value) -> &serde_json::Value {
    val.get("data").unwrap_or(val)
}

fn str_field(obj: &serde_json::Value, key: &str) -> String {
    obj.get(key)
        .map(unwrap_mako_val)
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .trim()
        .to_string()
}

pub fn parse_mako_json(raw: &str) -> Vec<NotificationItem> {
    let Ok(root) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(outer) = root.get("data").and_then(|d| d.as_array()) else {
        return Vec::new();
    };
    let Some(list) = outer.first().and_then(|arr| arr.as_array()) else {
        return Vec::new();
    };

    let mut items = Vec::new();
    for entry in list {
        let id = entry
            .get("id")
            .map(unwrap_mako_val)
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        if id == 0 {
            continue;
        }
        let app_name = {
            let n = str_field(entry, "app-name");
            if n.is_empty() { "System".into() } else { n }
        };
        let app_icon = str_field(entry, "app-icon");
        let summary = str_field(entry, "summary");
        let body = str_field(entry, "body");
        let urgency = {
            let u = str_field(entry, "urgency");
            if u.is_empty() { "normal".into() } else { u }
        };

        let mut actions = Vec::new();
        if let Some(map) = entry
            .get("actions")
            .map(unwrap_mako_val)
            .and_then(|v| v.as_object())
        {
            for (k, v) in map {
                if let Some(label) = v.as_str() {
                    actions.push(NotificationAction {
                        key: k.clone(),
                        label: label.to_string(),
                    });
                }
            }
        }

        let timestamp = gtk::glib::DateTime::now_local()
            .ok()
            .and_then(|dt| dt.format("%H:%M").ok())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "now".into());

        items.push(NotificationItem {
            id,
            app_name,
            app_icon,
            summary,
            body,
            urgency,
            timestamp,
            actions,
        });
    }
    items
}

pub fn group_by_app(items: &[NotificationItem]) -> Vec<(String, Vec<NotificationItem>)> {
    let mut groups: BTreeMap<String, Vec<NotificationItem>> = BTreeMap::new();
    for item in items {
        groups
            .entry(item.app_name.clone())
            .or_default()
            .push(item.clone());
    }
    groups.into_iter().collect()
}

pub fn history_path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state")
        });
    base.join("pixel-niri/notifications-history.json")
}

pub fn load_persisted_history() -> Vec<NotificationItem> {
    fs::read(history_path())
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<NotificationItem>>(&b).ok())
        .unwrap_or_default()
}

pub fn save_persisted_history(items: &[NotificationItem]) {
    let path = history_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let capped: Vec<_> = items.iter().take(50).cloned().collect();
    if let Ok(bytes) = serde_json::to_vec_pretty(&capped) {
        let _ = fs::write(path, bytes);
    }
}

pub fn list_active() -> Result<Vec<NotificationItem>, String> {
    let out = Command::new("makoctl")
        .arg("list")
        .output()
        .map_err(|e| format!("makoctl unavailable: {e}"))?;
    if !out.status.success() {
        return Err("Notification daemon (mako) is not running".into());
    }
    Ok(parse_mako_json(&String::from_utf8_lossy(&out.stdout)))
}

pub fn list_history() -> Vec<NotificationItem> {
    let mako_hist = Command::new("makoctl")
        .arg("history")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_mako_json(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();

    let mut merged = mako_hist;
    for old in load_persisted_history() {
        if !merged
            .iter()
            .any(|n| n.id == old.id && n.summary == old.summary && n.app_name == old.app_name)
        {
            merged.push(old);
        }
    }
    merged.truncate(50);
    if !merged.is_empty() {
        save_persisted_history(&merged);
    }
    merged
}

pub fn dismiss(id: u32) -> Result<(), String> {
    let out = Command::new("makoctl")
        .args(["dismiss", "-n", &id.to_string()])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn dismiss_all() -> Result<(), String> {
    let out = Command::new("makoctl")
        .args(["dismiss", "-a"])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn invoke_action(id: u32, key: &str) -> Result<(), String> {
    let out = Command::new("makoctl")
        .args(["invoke", "-n", &id.to_string(), key])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn read_dnd() -> Option<bool> {
    let out = Command::new("makoctl").arg("mode").output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .any(|l| l.trim() == "do-not-disturb"),
    )
}

pub fn set_dnd(enabled: bool) -> Result<(), String> {
    let flag = if enabled { "-a" } else { "-r" };
    let out = Command::new("makoctl")
        .args(["mode", flag, "do-not-disturb"])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mako_json_and_groups_by_app() {
        let json = r#"{
            "data": [[
                {
                    "id": {"data": 42},
                    "app-name": {"data": "Firefox"},
                    "app-icon": {"data": "firefox"},
                    "summary": {"data": "Download complete"},
                    "body": {"data": "archlinux.iso finished"},
                    "urgency": {"data": "normal"},
                    "actions": {"data": {"default": "Open"}}
                },
                {
                    "id": {"data": 43},
                    "app-name": {"data": "Firefox"},
                    "app-icon": {"data": "firefox"},
                    "summary": {"data": "Update ready"},
                    "body": {"data": "Restart to apply"},
                    "urgency": {"data": "low"}
                }
            ]]
        }"#;
        let items = parse_mako_json(json);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, 42);
        assert_eq!(items[0].actions[0].label, "Open");
        let groups = group_by_app(&items);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].0, "Firefox");
        assert_eq!(groups[0].1.len(), 2);
    }
}
