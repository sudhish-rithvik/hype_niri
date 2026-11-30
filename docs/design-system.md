# Project Pixel Niri — Material You Design System

This document defines the visual design foundation for **Project Pixel Niri** established in Phase 2. Every desktop component (top bar, quick settings, dock, launcher, At a Glance, notification centre, and GTK dialogs) consumes these shared tokens and component classes.

---

## 1. Dynamic Colour Engine (`crates/native/src/theme.rs`)

### How It Works
1. **Seed Extraction**: When `accent` is `wallpaper`, `theme.rs` downsamples the active wallpaper to `64×64` using `image` and scores 36 Oklch hue buckets weighted by chroma and perceptual lightness, ignoring near-black, near-white, and achromatic pixels. Monochrome wallpapers fall back to Pixel Blue (`#1a73e8`).
2. **Tonal Palette Generation**: Using perceptual **Oklab / Oklch** with binary-search sRGB gamut clamping, a single seed colour generates coordinated **Light** and **Dark** palettes with WCAG AA (`>= 4.5:1`) contrast verified by unit tests.
3. **Accent Sources**:
   - `wallpaper` (dynamic from current wallpaper)
   - `blue` (`#1a73e8`), `purple` (`#7e57c2`), `green` (`#1e8e3e`), `neutral` (`#5f6368`), or `#RRGGBB` custom hex
4. **Theme Modes**:
   - `light`
   - `dark`
   - `auto` (resolves to `light` from `07:00–19:00` local time and `dark` from `19:00–07:00`)

### CLI Usage
```bash
hype-control theme status
hype-control theme apply
hype-control theme set-mode <light|dark|auto|toggle>
hype-control theme set-accent <wallpaper|blue|purple|green|neutral|#RRGGBB>
```

### Generated Artifacts (`$XDG_CONFIG_HOME/pixel-niri/`)
| File | Consumers |
| :--- | :--- |
| `theme.json` | Persisted mode, accent source, seed hex, and full Light & Dark palettes |
| `tokens.css` | GTK3/GTK4 (`config/gtk/gtk.css`), `libadwaita`, Waybar, and `pixel-shell` |
| `niri-theme.kdl` | Niri window border `active-color` and `inactive-color` |
| `alacritty-theme.toml` | Terminal primary/cursor/selection colours |
| `hyprlock-theme.conf` | Lock screen surface, text, and accent variables |

`hype-control theme` also updates `gsettings org.gnome.desktop.interface color-scheme` (`prefer-light` / `prefer-dark`) so `libadwaita` (`AdwStyleManager`) applications follow light/dark transitions automatically.

---

## 2. Semantic Colour Tokens

| Token | Role |
| :--- | :--- |
| `md_primary` / `md_on_primary` | High-emphasis CTAs, active toggles, focused rings |
| `md_primary_container` / `md_on_primary_container` | Tonal active pills, selected chips |
| `md_secondary` / `md_on_secondary` | Supporting accents |
| `md_secondary_container` / `md_on_secondary_container` | Secondary buttons, status pills |
| `md_tertiary` / `md_tertiary_container` | Complementary (+60° hue) highlights |
| `md_background` / `md_on_background` | Base canvas |
| `md_surface` / `md_on_surface` | Default surface & primary text |
| `md_surface_variant` / `md_on_surface_variant` | Muted labels, captions, secondary icons |
| `md_surface_container_{lowest,low, ,high,highest}` | 5-step tonal elevation hierarchy (replaces heavy drop shadows) |
| `md_outline` / `md_outline_variant` | Subtle 1px borders and dividers |
| `md_error` / `md_error_container` | Destructive actions and alerts |

---

## 3. Typography (`config/fontconfig/60-hype-niri-fonts.conf`)

- **UI Sans-Serif**: `Plus Jakarta Sans` → `Inter` → `Adwaita Sans` → `Roboto` → `Noto Sans`
- **Monospace**: `JetBrains Mono` → `JetBrainsMono Nerd Font`

| Class | Size / Weight | Usage |
| :--- | :--- | :--- |
| `.display-large` | `36pt` / `600` | At a Glance clock |
| `.display-medium` | `26pt` / `600` | Lock screen / hero headers |
| `.headline-medium` | `16pt` / `600` | Panel titles |
| `.title-large` / `.title-medium` | `13.5pt` / `11pt` (`600`) | Cards, notifications, section headers |
| `.body-medium` | `10pt` / `400` | Primary body copy |
| `.label-large` | `10pt` / `600` | Buttons, pills, tabs |
| `.caption` | `8.5pt` / `500` | Timestamps, secondary metadata |

---

## 4. Component Design System (`config/gtk/pixel-components.css`)

- **Corner Radii**: `28px` (search pills), `24px` (floating panels), `20px` (cards & notifications), `12px` (inputs), `999px` (pill buttons, toggles, sliders, status chips).
- **Spacing & Borders**: `14px–16px` card padding, `1px` `md_outline_variant` borders, subtle shadows on elevated popovers/panels only.
- **Animations**: Restrained `160ms–180ms` transitions using Material 3 standard easing `cubic-bezier(0.2, 0.0, 0.0, 1.0)` with zero continuous CPU/GPU polling.
