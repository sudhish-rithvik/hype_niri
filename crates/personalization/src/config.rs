use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersonalizationConfig {
    pub wallpaper_dir: String,
    pub extra_wallpapers: Vec<String>,
    pub hidden_wallpapers: Vec<String>,
    /// "crop" | "fit" | "no" | "stretch"
    pub scaling_mode: String,
    pub slideshow_enabled: bool,
    pub slideshow_interval_mins: u32,
    pub per_monitor: HashMap<String, String>,
}

impl Default for PersonalizationConfig {
    fn default() -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        Self {
            wallpaper_dir: home.join("pictures/wallpapers").to_string_lossy().into_owned(),
            extra_wallpapers: Vec::new(),
            hidden_wallpapers: Vec::new(),
            scaling_mode: "crop".into(),
            slideshow_enabled: false,
            slideshow_interval_mins: 30,
            per_monitor: HashMap::new(),
        }
    }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        });
    base.join("pixel-niri/personalization.json")
}

pub fn load() -> PersonalizationConfig {
    let path = config_path();
    if let Ok(bytes) = fs::read(&path)
        && let Ok(cfg) = serde_json::from_slice::<PersonalizationConfig>(&bytes)
    {
        return cfg;
    }
    PersonalizationConfig::default()
}

pub fn save(cfg: &PersonalizationConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let bytes = serde_json::to_vec_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(path, bytes).map_err(|e| e.to_string())
}

pub fn collect_gallery(cfg: &PersonalizationConfig) -> Vec<(PathBuf, bool)> {
    let hidden: HashSet<&str> = cfg.hidden_wallpapers.iter().map(String::as_str).collect();
    let mut seen = HashSet::new();
    let mut items = Vec::new();

    let dir = PathBuf::from(&cfg.wallpaper_dir);
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if is_image(&p) {
                let s = p.to_string_lossy().into_owned();
                if !hidden.contains(s.as_str()) && seen.insert(s) {
                    items.push((p, false));
                }
            }
        }
    }
    for extra in &cfg.extra_wallpapers {
        let p = PathBuf::from(extra);
        if p.is_file() && is_image(&p) && !hidden.contains(extra.as_str()) && seen.insert(extra.clone()) {
            items.push((p, true));
        }
    }
    items.sort_by(|a, b| a.0.file_name().cmp(&b.0.file_name()));
    items
}

fn is_image(path: &Path) -> bool {
    path.is_file()
        && path.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp"
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_wallpapers_without_deleting_files() {
        let dir = tempfile::tempdir().unwrap();
        let img = dir.path().join("mountain.png");
        fs::write(&img, b"fake").unwrap();

        let mut cfg = PersonalizationConfig {
            wallpaper_dir: dir.path().to_string_lossy().into_owned(),
            ..Default::default()
        };
        assert_eq!(collect_gallery(&cfg).len(), 1);
        cfg.hidden_wallpapers.push(img.to_string_lossy().into_owned());
        assert_eq!(collect_gallery(&cfg).len(), 0);
        assert!(img.is_file());
    }
}
