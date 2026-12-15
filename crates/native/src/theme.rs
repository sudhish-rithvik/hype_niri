//! Material You (Material 3) dynamic colour engine, palette persistence, and token emitters.
use crate::{Result, err, runtime};
use image::{ImageReader, imageops::FilterType};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn from_hex(hex: &str) -> Result<Self> {
        let raw = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
        if raw.len() != 6 {
            return Err(err(format!("Invalid hex colour: {hex}")));
        }
        let r = u8::from_str_radix(&raw[0..2], 16).map_err(|_| err(format!("Invalid hex: {hex}")))?;
        let g = u8::from_str_radix(&raw[2..4], 16).map_err(|_| err(format!("Invalid hex: {hex}")))?;
        let b = u8::from_str_radix(&raw[4..6], 16).map_err(|_| err(format!("Invalid hex: {hex}")))?;
        Ok(Self { r, g, b })
    }

    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    pub fn to_rgba_css(self, alpha: f32) -> String {
        format!("rgba({}, {}, {}, {:.2})", self.r, self.g, self.b, alpha.clamp(0.0, 1.0))
    }

    pub fn relative_luminance(self) -> f64 {
        let lin = |c: u8| {
            let s = f64::from(c) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    pub fn contrast_ratio(self, other: Self) -> f64 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }
}

fn srgb_to_linear(c: u8) -> f64 {
    let s = f64::from(c) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(v: f64) -> u8 {
    let clamped = v.clamp(0.0, 1.0);
    let s = if clamped <= 0.0031308 {
        12.92 * clamped
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

#[derive(Clone, Copy, Debug)]
struct Oklch {
    l: f64,
    c: f64,
    h: f64, // radians
}

fn rgb_to_oklch(color: Color) -> Oklch {
    let r = srgb_to_linear(color.r);
    let g = srgb_to_linear(color.g);
    let b = srgb_to_linear(color.b);

    let l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b;
    let m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b;
    let s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b;

    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();

    let ok_l = 0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_;
    let ok_a = 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_;
    let ok_b = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_;

    let c = (ok_a * ok_a + ok_b * ok_b).sqrt();
    let h = ok_b.atan2(ok_a);
    Oklch { l: ok_l, c, h }
}

fn oklch_to_linear_rgb(ok_l: f64, c: f64, h: f64) -> (f64, f64, f64) {
    let ok_a = c * h.cos();
    let ok_b = c * h.sin();

    let l_ = ok_l + 0.3963377774 * ok_a + 0.2158037573 * ok_b;
    let m_ = ok_l - 0.1055613458 * ok_a - 0.0638541728 * ok_b;
    let s_ = ok_l - 0.0894841775 * ok_a - 1.2914855480 * ok_b;

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    let r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
    let g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
    let b = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;
    (r, g, b)
}

fn in_srgb_gamut(r: f64, g: f64, b: f64) -> bool {
    const EPS: f64 = 1e-4;
    (-EPS..=1.0 + EPS).contains(&r)
        && (-EPS..=1.0 + EPS).contains(&g)
        && (-EPS..=1.0 + EPS).contains(&b)
}

/// Convert Oklch to sRGB with binary-search chroma gamut clamping.
fn oklch_to_srgb(ok_l: f64, c: f64, h: f64) -> Color {
    let ok_l = ok_l.clamp(0.0, 1.0);
    if ok_l <= 0.0 {
        return Color::new(0, 0, 0);
    }
    if ok_l >= 1.0 {
        return Color::new(255, 255, 255);
    }
    let (r, g, b) = oklch_to_linear_rgb(ok_l, c, h);
    if in_srgb_gamut(r, g, b) {
        return Color::new(linear_to_srgb(r), linear_to_srgb(g), linear_to_srgb(b));
    }
    let mut lo = 0.0;
    let mut hi = c;
    for _ in 0..16 {
        let mid = 0.5 * (lo + hi);
        let (mr, mg, mb) = oklch_to_linear_rgb(ok_l, mid, h);
        if in_srgb_gamut(mr, mg, mb) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let (fr, fg, fb) = oklch_to_linear_rgb(ok_l, lo, h);
    Color::new(linear_to_srgb(fr), linear_to_srgb(fg), linear_to_srgb(fb))
}

/// Map Material 3 tone (0..100) to Oklab perceptual lightness.
fn tone_color(hue: f64, chroma: f64, tone: f64) -> Color {
    let t = (tone / 100.0).clamp(0.0, 1.0);
    // Perceptual curve matching Material 3 charcoal dark surfaces (tone 6..24) and airy light surfaces.
    let ok_l = 0.08 + 0.92 * t.powf(0.75);
    let ok_l = if tone <= 0.0 { 0.0 } else if tone >= 100.0 { 1.0 } else { ok_l };
    oklch_to_srgb(ok_l, chroma, hue)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    pub primary: String,
    pub on_primary: String,
    pub primary_container: String,
    pub on_primary_container: String,
    pub secondary: String,
    pub on_secondary: String,
    pub secondary_container: String,
    pub on_secondary_container: String,
    pub tertiary: String,
    pub on_tertiary: String,
    pub tertiary_container: String,
    pub on_tertiary_container: String,
    pub background: String,
    pub on_background: String,
    pub surface: String,
    pub on_surface: String,
    pub surface_variant: String,
    pub on_surface_variant: String,
    pub surface_container_lowest: String,
    pub surface_container_low: String,
    pub surface_container: String,
    pub surface_container_high: String,
    pub surface_container_highest: String,
    pub outline: String,
    pub outline_variant: String,
    pub error: String,
    pub on_error: String,
    pub error_container: String,
    pub on_error_container: String,
    pub shadow: String,
    pub scrim: String,
}

impl Palette {
    pub fn from_seed(seed: Color, dark: bool, neutral: bool) -> Self {
        let base = rgb_to_oklch(seed);
        let h = base.h;
        let h_tertiary = h + std::f64::consts::FRAC_PI_3; // +60°
        let c_primary = if neutral { 0.015 } else { base.c.clamp(0.11, 0.18) };
        let c_secondary = if neutral { 0.010 } else { (c_primary * 0.42).clamp(0.035, 0.075) };
        let c_tertiary = if neutral { 0.015 } else { (c_primary * 0.68).clamp(0.06, 0.13) };
        let c_neutral = if neutral { 0.004 } else { 0.012 };
        let c_neutral_var = if neutral { 0.008 } else { 0.024 };

        if dark {
            Self {
                primary: tone_color(h, c_primary * 0.88, 78.0).to_hex(),
                on_primary: tone_color(h, c_primary, 18.0).to_hex(),
                primary_container: tone_color(h, c_primary * 0.90, 29.0).to_hex(),
                on_primary_container: tone_color(h, c_primary * 0.70, 90.0).to_hex(),
                secondary: tone_color(h, c_secondary, 78.0).to_hex(),
                on_secondary: tone_color(h, c_secondary, 18.0).to_hex(),
                secondary_container: tone_color(h, c_secondary, 29.0).to_hex(),
                on_secondary_container: tone_color(h, c_secondary, 90.0).to_hex(),
                tertiary: tone_color(h_tertiary, c_tertiary * 0.88, 78.0).to_hex(),
                on_tertiary: tone_color(h_tertiary, c_tertiary, 18.0).to_hex(),
                tertiary_container: tone_color(h_tertiary, c_tertiary * 0.90, 29.0).to_hex(),
                on_tertiary_container: tone_color(h_tertiary, c_tertiary * 0.70, 90.0).to_hex(),
                background: tone_color(h, c_neutral, 8.0).to_hex(),
                on_background: tone_color(h, c_neutral, 91.0).to_hex(),
                surface: tone_color(h, c_neutral, 8.0).to_hex(),
                on_surface: tone_color(h, c_neutral, 91.0).to_hex(),
                surface_variant: tone_color(h, c_neutral_var, 26.0).to_hex(),
                on_surface_variant: tone_color(h, c_neutral_var, 78.0).to_hex(),
                surface_container_lowest: tone_color(h, c_neutral, 5.0).to_hex(),
                surface_container_low: tone_color(h, c_neutral, 11.0).to_hex(),
                surface_container: tone_color(h, c_neutral, 14.0).to_hex(),
                surface_container_high: tone_color(h, c_neutral, 18.0).to_hex(),
                surface_container_highest: tone_color(h, c_neutral, 23.0).to_hex(),
                outline: tone_color(h, c_neutral_var, 58.0).to_hex(),
                outline_variant: tone_color(h, c_neutral_var, 28.0).to_hex(),
                error: "#f2b8b5".into(),
                on_error: "#601410".into(),
                error_container: "#8c1d18".into(),
                on_error_container: "#f9dedc".into(),
                shadow: "#000000".into(),
                scrim: "#000000".into(),
            }
        } else {
            Self {
                primary: tone_color(h, c_primary, 38.0).to_hex(),
                on_primary: "#ffffff".into(),
                primary_container: tone_color(h, c_primary * 0.55, 91.0).to_hex(),
                on_primary_container: tone_color(h, c_primary, 14.0).to_hex(),
                secondary: tone_color(h, c_secondary, 38.0).to_hex(),
                on_secondary: "#ffffff".into(),
                secondary_container: tone_color(h, c_secondary, 91.0).to_hex(),
                on_secondary_container: tone_color(h, c_secondary, 14.0).to_hex(),
                tertiary: tone_color(h_tertiary, c_tertiary, 38.0).to_hex(),
                on_tertiary: "#ffffff".into(),
                tertiary_container: tone_color(h_tertiary, c_tertiary * 0.55, 91.0).to_hex(),
                on_tertiary_container: tone_color(h_tertiary, c_tertiary, 14.0).to_hex(),
                background: tone_color(h, c_neutral, 98.5).to_hex(),
                on_background: tone_color(h, c_neutral, 12.0).to_hex(),
                surface: tone_color(h, c_neutral, 98.5).to_hex(),
                on_surface: tone_color(h, c_neutral, 12.0).to_hex(),
                surface_variant: tone_color(h, c_neutral_var, 91.0).to_hex(),
                on_surface_variant: tone_color(h, c_neutral_var, 32.0).to_hex(),
                surface_container_lowest: "#ffffff".into(),
                surface_container_low: tone_color(h, c_neutral, 96.5).to_hex(),
                surface_container: tone_color(h, c_neutral, 94.5).to_hex(),
                surface_container_high: tone_color(h, c_neutral, 92.0).to_hex(),
                surface_container_highest: tone_color(h, c_neutral, 89.5).to_hex(),
                outline: tone_color(h, c_neutral_var, 48.0).to_hex(),
                outline_variant: tone_color(h, c_neutral_var, 81.0).to_hex(),
                error: "#b3261e".into(),
                on_error: "#ffffff".into(),
                error_container: "#f9dedc".into(),
                on_error_container: "#410e0b".into(),
                shadow: "#000000".into(),
                scrim: "#000000".into(),
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    Light,
    Dark,
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeSchedule {
    pub light_hour: u8,
    pub dark_hour: u8,
}

impl Default for ThemeSchedule {
    fn default() -> Self {
        Self {
            light_hour: 7,
            dark_hour: 19,
        }
    }
}

impl ThemeMode {
    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "light" => Ok(Self::Light),
            "dark" => Ok(Self::Dark),
            "auto" => Ok(Self::Auto),
            _ => Err(err(format!("Unknown theme mode: {value} (expected light|dark|auto)"))),
        }
    }

    pub fn resolve(self) -> ResolvedMode {
        self.resolve_with_schedule(ThemeSchedule::default())
    }

    pub fn resolve_with_schedule(self, schedule: ThemeSchedule) -> ResolvedMode {
        match self {
            Self::Light => ResolvedMode::Light,
            Self::Dark => ResolvedMode::Dark,
            Self::Auto => {
                let hour = gtk::glib::DateTime::now_local()
                    .map(|dt| dt.hour() as u8)
                    .unwrap_or(20);
                let is_day = if schedule.light_hour <= schedule.dark_hour {
                    hour >= schedule.light_hour && hour < schedule.dark_hour
                } else {
                    hour >= schedule.light_hour || hour < schedule.dark_hour
                };
                if is_day {
                    ResolvedMode::Light
                } else {
                    ResolvedMode::Dark
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResolvedMode {
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccentSource {
    Wallpaper,
    Blue,
    Purple,
    Green,
    Neutral,
    Custom(String),
}

impl AccentSource {
    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "wallpaper" => Ok(Self::Wallpaper),
            "blue" => Ok(Self::Blue),
            "purple" => Ok(Self::Purple),
            "green" => Ok(Self::Green),
            "neutral" => Ok(Self::Neutral),
            other if other.starts_with('#') || other.len() == 6 => {
                let parsed = Color::from_hex(other)?;
                Ok(Self::Custom(parsed.to_hex()))
            }
            _ => Err(err(format!(
                "Unknown accent source: {value} (expected wallpaper|blue|purple|green|neutral|#RRGGBB)"
            ))),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeState {
    pub mode: ThemeMode,
    pub resolved_mode: ResolvedMode,
    #[serde(default)]
    pub schedule: ThemeSchedule,
    pub accent: AccentSource,
    pub seed: String,
    pub wallpaper_path: Option<String>,
    pub light: Palette,
    pub dark: Palette,
}

impl ThemeState {
    pub fn active_palette(&self) -> &Palette {
        match self.resolved_mode {
            ResolvedMode::Light => &self.light,
            ResolvedMode::Dark => &self.dark,
        }
    }
}

pub const DEFAULT_BLUE: Color = Color::new(0x1A, 0x73, 0xE8);
pub const DEFAULT_PURPLE: Color = Color::new(0x7E, 0x57, 0xC2);
pub const DEFAULT_GREEN: Color = Color::new(0x1E, 0x8E, 0x3E);
pub const DEFAULT_NEUTRAL: Color = Color::new(0x5F, 0x63, 0x68);

/// Extract a vibrant Material You seed colour from a wallpaper image.
pub fn extract_seed_from_image(path: &Path) -> Result<Color> {
    let reader = ImageReader::open(path)?.with_guessed_format()?;
    let img = reader.decode()?.resize_exact(64, 64, FilterType::Triangle).to_rgb8();

    const BINS: usize = 36;
    let mut scores = [0.0_f64; BINS];
    let mut sum_r = [0.0_f64; BINS];
    let mut sum_g = [0.0_f64; BINS];
    let mut sum_b = [0.0_f64; BINS];
    let mut weights = [0.0_f64; BINS];

    for pixel in img.pixels() {
        let color = Color::new(pixel[0], pixel[1], pixel[2]);
        let lch = rgb_to_oklch(color);
        if lch.l < 0.16 || lch.l > 0.90 || lch.c < 0.035 {
            continue;
        }
        let mut deg = lch.h.to_degrees();
        if deg < 0.0 {
            deg += 360.0;
        }
        let bin = ((deg / 10.0).floor() as usize).min(BINS - 1);
        let weight = lch.c * (1.0 - (lch.l - 0.55).abs());
        scores[bin] += weight;
        sum_r[bin] += f64::from(color.r) * weight;
        sum_g[bin] += f64::from(color.g) * weight;
        sum_b[bin] += f64::from(color.b) * weight;
        weights[bin] += weight;
    }

    let best = scores
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .filter(|(_, score)| **score > 0.0);

    match best {
        Some((bin, _)) if weights[bin] > 0.0 => Ok(Color::new(
            (sum_r[bin] / weights[bin]).round().clamp(0.0, 255.0) as u8,
            (sum_g[bin] / weights[bin]).round().clamp(0.0, 255.0) as u8,
            (sum_b[bin] / weights[bin]).round().clamp(0.0, 255.0) as u8,
        )),
        _ => Ok(DEFAULT_BLUE),
    }
}

pub fn theme_dir() -> PathBuf {
    runtime::config_dir().join("pixel-niri")
}

fn state_file() -> PathBuf {
    theme_dir().join("theme.json")
}

fn current_wallpaper_path() -> Option<PathBuf> {
    let link = runtime::state_dir().join("niri/current_wallpaper");
    fs::canonicalize(&link).ok().filter(|p| p.is_file())
}

pub fn load_or_default() -> ThemeState {
    if let Ok(bytes) = fs::read(state_file())
        && let Ok(state) = serde_json::from_slice::<ThemeState>(&bytes)
    {
        return state;
    }
    build_state(ThemeMode::Dark, AccentSource::Wallpaper, current_wallpaper_path().as_deref())
}

fn cache_file() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| runtime::home().unwrap_or_default().join(".cache"));
    base.join("pixel-niri/palette-cache.json")
}

fn cache_key(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(format!("{}:{}:{}", path.display(), meta.len(), mtime))
}

pub fn extract_seed_cached(path: &Path) -> Result<Color> {
    let key = cache_key(path);
    let mut cache: std::collections::HashMap<String, String> = fs::read(cache_file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if let Some(k) = &key
        && let Some(hex) = cache.get(k)
        && let Ok(c) = Color::from_hex(hex)
    {
        return Ok(c);
    }
    let seed = extract_seed_from_image(path)?;
    if let Some(k) = key {
        cache.insert(k, seed.to_hex());
        if let Some(parent) = cache_file().parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(bytes) = serde_json::to_vec(&cache) {
            let _ = runtime::atomic_write(&cache_file(), &bytes);
        }
    }
    Ok(seed)
}

pub fn build_state(mode: ThemeMode, accent: AccentSource, wallpaper: Option<&Path>) -> ThemeState {
    build_state_with_schedule(mode, ThemeSchedule::default(), accent, wallpaper)
}

pub fn build_state_with_schedule(
    mode: ThemeMode,
    schedule: ThemeSchedule,
    accent: AccentSource,
    wallpaper: Option<&Path>,
) -> ThemeState {
    let is_neutral = matches!(accent, AccentSource::Neutral);
    let seed = match &accent {
        AccentSource::Wallpaper => wallpaper
            .and_then(|p| extract_seed_cached(p).ok())
            .unwrap_or(DEFAULT_BLUE),
        AccentSource::Blue => DEFAULT_BLUE,
        AccentSource::Purple => DEFAULT_PURPLE,
        AccentSource::Green => DEFAULT_GREEN,
        AccentSource::Neutral => DEFAULT_NEUTRAL,
        AccentSource::Custom(hex) => Color::from_hex(hex).unwrap_or(DEFAULT_BLUE),
    };
    let resolved_mode = mode.resolve_with_schedule(schedule);
    ThemeState {
        mode,
        resolved_mode,
        schedule,
        accent,
        seed: seed.to_hex(),
        wallpaper_path: wallpaper.map(|p| p.to_string_lossy().into_owned()),
        light: Palette::from_seed(seed, false, is_neutral),
        dark: Palette::from_seed(seed, true, is_neutral),
    }
}

pub fn render_tokens_css(state: &ThemeState) -> String {
    let p = state.active_palette();
    let is_dark = matches!(state.resolved_mode, ResolvedMode::Dark);
    let surface_glass = Color::from_hex(&p.surface_container)
        .unwrap_or(DEFAULT_NEUTRAL)
        .to_rgba_css(0.90);
    let mac_glass = Color::from_hex(&p.surface_container)
        .unwrap_or(DEFAULT_NEUTRAL)
        .to_rgba_css(if is_dark { 0.46 } else { 0.62 });
    let mac_pill = Color::from_hex(&p.surface_container_high)
        .unwrap_or(DEFAULT_NEUTRAL)
        .to_rgba_css(if is_dark { 0.36 } else { 0.50 });
    let mac_pill_hover = Color::from_hex(&p.surface_container_highest)
        .unwrap_or(DEFAULT_NEUTRAL)
        .to_rgba_css(if is_dark { 0.54 } else { 0.68 });
    let mac_border = if is_dark {
        "rgba(255, 255, 255, 0.11)"
    } else {
        "rgba(0, 0, 0, 0.08)"
    };
    let mac_highlight = if is_dark {
        "rgba(255, 255, 255, 0.07)"
    } else {
        "rgba(255, 255, 255, 0.45)"
    };
    let hover_tint = Color::from_hex(&p.on_surface)
        .unwrap_or(DEFAULT_NEUTRAL)
        .to_rgba_css(0.08);
    let active_tint = Color::from_hex(&p.on_surface)
        .unwrap_or(DEFAULT_NEUTRAL)
        .to_rgba_css(0.14);

    format!(
        "/* Generated by Project Pixel Niri ({:?} / {:?} / seed {}) */\n\
@define-color md_primary {};\n\
@define-color md_on_primary {};\n\
@define-color md_primary_container {};\n\
@define-color md_on_primary_container {};\n\
@define-color md_secondary {};\n\
@define-color md_on_secondary {};\n\
@define-color md_secondary_container {};\n\
@define-color md_on_secondary_container {};\n\
@define-color md_tertiary {};\n\
@define-color md_on_tertiary {};\n\
@define-color md_tertiary_container {};\n\
@define-color md_on_tertiary_container {};\n\
@define-color md_background {};\n\
@define-color md_on_background {};\n\
@define-color md_surface {};\n\
@define-color md_on_surface {};\n\
@define-color md_surface_variant {};\n\
@define-color md_on_surface_variant {};\n\
@define-color md_surface_container_lowest {};\n\
@define-color md_surface_container_low {};\n\
@define-color md_surface_container {};\n\
@define-color md_surface_container_high {};\n\
@define-color md_surface_container_highest {};\n\
@define-color md_outline {};\n\
@define-color md_outline_variant {};\n\
@define-color md_error {};\n\
@define-color md_on_error {};\n\
@define-color md_error_container {};\n\
@define-color md_on_error_container {};\n\
@define-color md_shadow {};\n\
@define-color md_scrim {};\n\
@define-color md_surface_glass {};\n\
@define-color md_mac_glass {};\n\
@define-color md_mac_pill {};\n\
@define-color md_mac_pill_hover {};\n\
@define-color md_mac_border {};\n\
@define-color md_mac_highlight {};\n\
@define-color md_hover_tint {};\n\
@define-color md_active_tint {};\n",
        state.resolved_mode,
        state.accent,
        state.seed,
        p.primary,
        p.on_primary,
        p.primary_container,
        p.on_primary_container,
        p.secondary,
        p.on_secondary,
        p.secondary_container,
        p.on_secondary_container,
        p.tertiary,
        p.on_tertiary,
        p.tertiary_container,
        p.on_tertiary_container,
        p.background,
        p.on_background,
        p.surface,
        p.on_surface,
        p.surface_variant,
        p.on_surface_variant,
        p.surface_container_lowest,
        p.surface_container_low,
        p.surface_container,
        p.surface_container_high,
        p.surface_container_highest,
        p.outline,
        p.outline_variant,
        p.error,
        p.on_error,
        p.error_container,
        p.on_error_container,
        p.shadow,
        p.scrim,
        surface_glass,
        mac_glass,
        mac_pill,
        mac_pill_hover,
        mac_border,
        mac_highlight,
        hover_tint,
        active_tint,
    )
}

pub fn render_niri_kdl(state: &ThemeState) -> String {
    let p = state.active_palette();
    format!(
        "// Generated by Project Pixel Niri\n\
layout {{\n\
    border {{\n\
        active-color \"{}\"\n\
        inactive-color \"{}\"\n\
    }}\n\
}}\n",
        p.primary, p.outline_variant
    )
}

pub fn render_alacritty_toml(state: &ThemeState) -> String {
    let p = state.active_palette();
    format!(
        "# Generated by Project Pixel Niri\n\
[colors.primary]\n\
background = \"{}\"\n\
foreground = \"{}\"\n\n\
[colors.cursor]\n\
text = \"{}\"\n\
cursor = \"{}\"\n\n\
[colors.selection]\n\
text = \"{}\"\n\
background = \"{}\"\n",
        p.surface_container_lowest,
        p.on_surface,
        p.on_primary,
        p.primary,
        p.on_primary_container,
        p.primary_container
    )
}

pub fn render_hyprlock_conf(state: &ThemeState) -> String {
    let p = state.active_palette();
    let card_bg = Color::from_hex(&p.surface_container)
        .unwrap_or(DEFAULT_NEUTRAL)
        .to_rgba_css(0.84);
    format!(
        "# Generated by Project Pixel Niri\n\
$md_surface_glass = {card_bg}\n\
$md_on_surface = {}\n\
$md_primary = {}\n\
$md_outline = {}\n",
        p.on_surface, p.primary, p.outline_variant
    )
}

pub fn save_and_emit(state: &ThemeState) -> Result<()> {
    let dir = theme_dir();
    fs::create_dir_all(&dir)?;
    runtime::atomic_write(&state_file(), &serde_json::to_vec_pretty(state)?)?;
    runtime::atomic_write(&dir.join("tokens.css"), render_tokens_css(state).as_bytes())?;
    runtime::atomic_write(&dir.join("niri-theme.kdl"), render_niri_kdl(state).as_bytes())?;
    runtime::atomic_write(
        &dir.join("alacritty-theme.toml"),
        render_alacritty_toml(state).as_bytes(),
    )?;
    runtime::atomic_write(
        &dir.join("hyprlock-theme.conf"),
        render_hyprlock_conf(state).as_bytes(),
    )?;

    if std::env::var_os("PIXEL_NIRI_NO_GSETTINGS").is_none()
        && gtk::glib::find_program_in_path("gsettings").is_some()
    {
        let scheme = match state.resolved_mode {
            ResolvedMode::Light => "prefer-light",
            ResolvedMode::Dark => "prefer-dark",
        };
        let _ = Command::new("gsettings")
            .args(["set", "org.gnome.desktop.interface", "color-scheme", scheme])
            .status();
        sync_desktop_components();
    }
    Ok(())
}

fn sync_desktop_components() {
    for (proc_name, sig) in [
        ("pixel-dock", "-USR1"),
        ("pixel-widgets", "-USR1"),
        ("waybar", "-USR2"),
    ] {
        let _ = Command::new("pkill").args([sig, proc_name]).status();
    }
    let _ = Command::new("makoctl").arg("reload").status();
}

pub fn regenerate_for_wallpaper(wallpaper: &Path) -> Result<ThemeState> {
    let current = load_or_default();
    let updated = build_state_with_schedule(
        current.mode,
        current.schedule,
        current.accent,
        Some(wallpaper),
    );
    save_and_emit(&updated)?;
    Ok(updated)
}

pub async fn run(args: &[String]) -> Result<()> {
    let mut state = load_or_default();
    match args {
        [cmd] if cmd == "status" || cmd == "show" => {
            println!("{}", serde_json::to_string_pretty(&state)?);
            Ok(())
        }
        [cmd] if cmd == "apply" => {
            let wp = current_wallpaper_path();
            state = build_state_with_schedule(state.mode, state.schedule, state.accent, wp.as_deref());
            save_and_emit(&state)?;
            println!("Applied {:?} theme (accent: {:?}, seed: {})", state.resolved_mode, state.accent, state.seed);
            Ok(())
        }
        [cmd, mode] if cmd == "set-mode" => {
            let new_mode = if mode == "toggle" {
                match state.resolved_mode {
                    ResolvedMode::Light => ThemeMode::Dark,
                    ResolvedMode::Dark => ThemeMode::Light,
                }
            } else {
                ThemeMode::parse(mode)?
            };
            let wp = current_wallpaper_path();
            state = build_state_with_schedule(new_mode, state.schedule, state.accent, wp.as_deref());
            save_and_emit(&state)?;
            println!("Theme mode set to {:?} (resolved: {:?})", state.mode, state.resolved_mode);
            Ok(())
        }
        [cmd, accent] if cmd == "set-accent" => {
            let new_accent = AccentSource::parse(accent)?;
            let wp = current_wallpaper_path();
            state = build_state_with_schedule(state.mode, state.schedule, new_accent, wp.as_deref());
            save_and_emit(&state)?;
            println!("Theme accent set to {:?} (seed: {})", state.accent, state.seed);
            Ok(())
        }
        [cmd, light_h, dark_h] if cmd == "set-schedule" => {
            let lh: u8 = light_h.parse().map_err(|_| err("Invalid light hour (0-23)"))?;
            let dh: u8 = dark_h.parse().map_err(|_| err("Invalid dark hour (0-23)"))?;
            if lh > 23 || dh > 23 {
                return Err(err("Schedule hours must be between 0 and 23"));
            }
            let wp = current_wallpaper_path();
            state = build_state_with_schedule(
                state.mode,
                ThemeSchedule { light_hour: lh, dark_hour: dh },
                state.accent,
                wp.as_deref(),
            );
            save_and_emit(&state)?;
            println!("Schedule set: light at {lh:02}:00, dark at {dh:02}:00");
            Ok(())
        }
        [cmd, path] if cmd == "preview" => {
            let preview = build_state_with_schedule(
                state.mode,
                state.schedule,
                AccentSource::Wallpaper,
                Some(Path::new(path)),
            );
            println!("{}", serde_json::to_string_pretty(&preview)?);
            Ok(())
        }
        _ => Err(err(
            "Usage: hype-control theme {status|apply|set-mode <light|dark|auto|toggle>|set-accent <wallpaper|blue|purple|green|neutral|#RRGGBB>|set-schedule <light_hr> <dark_hr>|preview <path>}",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_wcag_aa(fg_hex: &str, bg_hex: &str, label: &str) {
        let fg = Color::from_hex(fg_hex).unwrap();
        let bg = Color::from_hex(bg_hex).unwrap();
        let ratio = fg.contrast_ratio(bg);
        assert!(
            ratio >= 4.5,
            "{label}: contrast {ratio:.2} ({fg_hex} on {bg_hex}) is below WCAG AA 4.5:1"
        );
    }

    #[test]
    fn palettes_meet_wcag_aa_contrast_across_all_presets() {
        for seed in [DEFAULT_BLUE, DEFAULT_PURPLE, DEFAULT_GREEN, DEFAULT_NEUTRAL] {
            let neutral = seed == DEFAULT_NEUTRAL;
            for dark in [false, true] {
                let p = Palette::from_seed(seed, dark, neutral);
                assert_wcag_aa(&p.on_primary, &p.primary, "on_primary");
                assert_wcag_aa(&p.on_primary_container, &p.primary_container, "on_primary_container");
                assert_wcag_aa(&p.on_secondary, &p.secondary, "on_secondary");
                assert_wcag_aa(&p.on_secondary_container, &p.secondary_container, "on_secondary_container");
                assert_wcag_aa(&p.on_tertiary, &p.tertiary, "on_tertiary");
                assert_wcag_aa(&p.on_tertiary_container, &p.tertiary_container, "on_tertiary_container");
                assert_wcag_aa(&p.on_background, &p.background, "on_background");
                assert_wcag_aa(&p.on_surface, &p.surface, "on_surface");
                assert_wcag_aa(&p.on_surface_variant, &p.surface_variant, "on_surface_variant");
                assert_wcag_aa(&p.on_surface, &p.surface_container, "on_surface on container");
                assert_wcag_aa(&p.on_surface, &p.surface_container_high, "on_surface on container_high");
                assert_wcag_aa(&p.on_error, &p.error, "on_error");
                assert_wcag_aa(&p.on_error_container, &p.error_container, "on_error_container");
            }
        }
    }

    #[test]
    fn wallpaper_seed_extraction_finds_dominant_hue() {
        let dir = tempfile::tempdir().unwrap();
        let img_path = dir.path().join("teal.png");
        let img = image::RgbImage::from_pixel(32, 32, image::Rgb([32, 160, 140]));
        img.save(&img_path).unwrap();

        let seed = extract_seed_from_image(&img_path).unwrap();
        assert!(seed.g > seed.r && seed.b > seed.r, "Expected teal-ish seed, got {seed:?}");
    }

    #[test]
    fn save_and_emit_writes_all_token_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", dir.path());
            std::env::set_var("PIXEL_NIRI_NO_GSETTINGS", "1");
        }
        let state = build_state(ThemeMode::Light, AccentSource::Purple, None);
        save_and_emit(&state).unwrap();

        let root = dir.path().join("pixel-niri");
        assert!(root.join("theme.json").is_file());
        assert!(root.join("tokens.css").is_file());
        assert!(root.join("niri-theme.kdl").is_file());
        assert!(root.join("alacritty-theme.toml").is_file());
        assert!(root.join("hyprlock-theme.conf").is_file());
        let css = fs::read_to_string(root.join("tokens.css")).unwrap();
        assert!(css.contains("@define-color md_primary"));
        assert!(css.contains("@define-color md_surface_container_high"));
    }
}
