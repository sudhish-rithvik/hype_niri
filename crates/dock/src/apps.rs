use crate::niri::NiriWindow;
use gtk::{gio, prelude::*};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DockConfig {
    pub favorites: Vec<String>,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            favorites: vec![
                "Alacritty.desktop".into(),
                "brave-browser.desktop".into(),
                "firefox.desktop".into(),
                "org.gnome.Nautilus.desktop".into(),
                "code.desktop".into(),
            ],
        }
    }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        });
    base.join("pixel-niri/dock.json")
}

pub fn load_favorites() -> Vec<String> {
    let path = config_path();
    if let Ok(bytes) = fs::read(&path)
        && let Ok(cfg) = serde_json::from_slice::<DockConfig>(&bytes)
        && !cfg.favorites.is_empty()
    {
        return cfg.favorites;
    }
    DockConfig::default().favorites
}

#[derive(Clone)]
pub struct DockItem {
    pub label: String,
    pub icon: Option<gio::Icon>,
    pub app: Option<gio::AppInfo>,
    pub window_ids: Vec<u64>,
    pub is_focused: bool,
}

fn normalize_id(raw: &str) -> String {
    raw.trim()
        .strip_suffix(".desktop")
        .unwrap_or(raw.trim())
        .to_ascii_lowercase()
}

pub fn build_items(favorites: &[String], windows: &[NiriWindow]) -> Vec<DockItem> {
    let all_apps = gio::AppInfo::all();
    let mut by_key: HashMap<String, gio::AppInfo> = HashMap::new();
    for app in &all_apps {
        if let Some(id) = app.id() {
            let key = normalize_id(&id);
            by_key.entry(key).or_insert_with(|| app.clone());
        }
        if let Some(desktop) = app.downcast_ref::<gio_unix::DesktopAppInfo>()
            && let Some(wm_class) = desktop.startup_wm_class()
        {
            by_key
                .entry(wm_class.to_ascii_lowercase())
                .or_insert_with(|| app.clone());
        }
    }

    let mut items: Vec<DockItem> = Vec::new();
    let mut index_by_key: HashMap<String, usize> = HashMap::new();

    for fav in favorites {
        let key = normalize_id(fav);
        if let Some(app) = by_key.get(&key)
            && !index_by_key.contains_key(&key)
        {
            index_by_key.insert(key, items.len());
            items.push(DockItem {
                label: app.display_name().to_string(),
                icon: app.icon(),
                app: Some(app.clone()),
                window_ids: Vec::new(),
                is_focused: false,
            });
        }
    }

    for win in windows {
        let Some(raw_app_id) = win.app_id.as_deref().filter(|s| !s.is_empty()) else {
            continue;
        };
        let key = normalize_id(raw_app_id);
        if let Some(&idx) = index_by_key.get(&key) {
            items[idx].window_ids.push(win.id);
            items[idx].is_focused |= win.is_focused;
        } else {
            let app = by_key.get(&key).cloned();
            let label = app
                .as_ref()
                .map(|a| a.display_name().to_string())
                .or_else(|| win.title.clone())
                .unwrap_or_else(|| raw_app_id.to_string());
            let icon = app.as_ref().and_then(|a| a.icon());
            index_by_key.insert(key, items.len());
            items.push(DockItem {
                label,
                icon,
                app,
                window_ids: vec![win.id],
                is_focused: win.is_focused,
            });
        }
    }

    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_running_windows_and_tracks_focus() {
        let windows = vec![
            NiriWindow {
                id: 10,
                app_id: Some("custom-app".into()),
                title: Some("Custom".into()),
                is_focused: true,
            },
            NiriWindow {
                id: 11,
                app_id: Some("custom-app".into()),
                title: Some("Custom 2".into()),
                is_focused: false,
            },
        ];
        let items = build_items(&[], &windows);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].window_ids, vec![10, 11]);
        assert!(items[0].is_focused);
    }
}
