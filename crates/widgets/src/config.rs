use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherConfig {
    /// "none" | "wttr" | "open-meteo"
    pub provider: String,
    /// Manual city/location name (e.g. "Bengaluru" or "London"). Never hardcoded.
    pub location: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

impl Default for WeatherConfig {
    fn default() -> Self {
        Self {
            provider: "none".into(),
            location: None,
            latitude: None,
            longitude: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AtAGlanceConfig {
    pub enabled: bool,
    pub show_clock: bool,
    pub show_date: bool,
    pub show_weather: bool,
    pub show_calendar: bool,
    pub show_battery: bool,
    pub show_alarm: bool,
}

impl Default for AtAGlanceConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            show_clock: true,
            show_date: true,
            show_weather: true,
            show_calendar: true,
            show_battery: true,
            show_alarm: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DashboardConfig {
    pub enabled: bool,
    pub show_cpu: bool,
    pub show_memory: bool,
    pub show_battery: bool,
    pub show_network: bool,
    pub show_storage: bool,
}

impl Default for DashboardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            show_cpu: true,
            show_memory: true,
            show_battery: true,
            show_network: true,
            show_storage: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetsConfig {
    pub enabled: bool,
    /// "compact" | "medium" | "large"
    pub size: String,
    /// "top-left" | "top-right" | "bottom-left" | "bottom-right" | "center"
    pub placement: String,
    /// Optional "light" | "dark" override; None follows Phase 2 theme.
    pub theme_override: Option<String>,
    pub weather: WeatherConfig,
    pub at_a_glance: AtAGlanceConfig,
    pub dashboard: DashboardConfig,
}

impl Default for WidgetsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            size: "medium".into(),
            placement: "top-left".into(),
            theme_override: None,
            weather: WeatherConfig::default(),
            at_a_glance: AtAGlanceConfig::default(),
            dashboard: DashboardConfig::default(),
        }
    }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        });
    base.join("pixel-niri/widgets.json")
}

pub fn load_config() -> WidgetsConfig {
    let path = config_path();
    if let Ok(bytes) = fs::read(&path)
        && let Ok(cfg) = serde_json::from_slice::<WidgetsConfig>(&bytes)
    {
        return cfg;
    }
    WidgetsConfig::default()
}
