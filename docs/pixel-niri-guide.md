# Project Pixel Niri — Architecture, Setup & Troubleshooting Guide

## 1. Architecture
Project Pixel Niri is a modular Material You desktop shell built on **Niri** (Wayland) and **Rust + GTK4 / gtk4-layer-shell**:

| Component | Binary / Config | Role |
| :--- | :--- | :--- |
| **Material You Engine** | `hype-control theme` ([theme.rs](file:///home/rithvik/documents/GitHub/desktop_niri/crates/native/src/theme.rs)) | Oklab/Oklch tonal palette generator, wallpaper seed extraction + cache, Light/Dark/Auto schedule, CSS/KDL/Hyprlock/Alacritty token emitter |
| **Top Panel** | Waybar ([config.jsonc](file:///home/rithvik/documents/GitHub/desktop_niri/config/waybar/config.jsonc)) | Workspaces, clock/date, tray, network, Bluetooth, audio, battery, Quick Settings & Notification triggers |
| **Bottom Dock** | `pixel-dock` ([crates/dock](file:///home/rithvik/documents/GitHub/desktop_niri/crates/dock)) | Floating dock with Niri IPC window tracking, pinned favourites, and launcher shortcut |
| **Quick Settings** | `pixel-quick-settings` ([crates/quick-settings](file:///home/rithvik/documents/GitHub/desktop_niri/crates/quick-settings)) | NetworkManager Wi-Fi, BlueZ Bluetooth, PowerProfiles, DND, Dark Mode, Night Light, Brightness, PipeWire volume, MPRIS media, Session actions |
| **Desktop Widgets** | `pixel-widgets` ([crates/widgets](file:///home/rithvik/documents/GitHub/desktop_niri/crates/widgets)) | At a Glance (clock, date, configurable weather, local `.ics`/EDS/khal calendar, battery, alarm) + System Dashboard (CPU, RAM, battery, net, storage) |
| **Launcher** | `hype-control app-launcher` ([launcher.rs](file:///home/rithvik/documents/GitHub/desktop_niri/crates/native/src/launcher.rs)) | Search-first GTK4 launcher with recents, favourites, category filters, and description search |
| **Notification & Media Shade** | `pixel-notifications` ([crates/notifications](file:///home/rithvik/documents/GitHub/desktop_niri/crates/notifications)) | Adapts `mako` (`makoctl list`/`history`/`dismiss`/`invoke`/`mode`) + MPRIS2 media player with album art & progress |
| **Personalization** | `pixel-style` ([crates/personalization](file:///home/rithvik/documents/GitHub/desktop_niri/crates/personalization)) | Wallpaper gallery, import/non-destructive hide, live palette swatch preview, scaling, slideshow |
| **Unified Settings** | `pixel-settings` ([crates/settings](file:///home/rithvik/documents/GitHub/desktop_niri/crates/settings)) | Central 8-tab GTK4 settings & diagnostics app |

---

## 2. Installation & Safe Deployment
1. Build and test inside the repository:
   ```bash
   cargo test --workspace --lib
   ```
2. Preview deployment without touching `~/.config`:
   ```bash
   ./scripts/deploy-pixel-niri.sh --dry-run
   ```
3. Deploy interactively (creates `~/.config-backup-pixel-*` first):
   ```bash
   ./scripts/deploy-pixel-niri.sh
   ```
   Use `--components bins,niri,waybar,gtk` to deploy a subset.

---

## 3. Configuration Files (`~/.config/pixel-niri/`)
- `theme.json`: Mode (`light`/`dark`/`auto`), `schedule` (`light_hour`/`dark_hour`), `accent`, and Light/Dark palettes.
- `tokens.css`: Generated `@define-color md_*` variables consumed by GTK4, Waybar, and all `pixel-*` components.
- `dock.json`: `{"favorites": ["Alacritty.desktop", ...]}`.
- `widgets.json`: Placement, size (`compact`/`medium`/`large`), weather provider (`none`/`wttr`/`open-meteo`) & location, section visibility.
- `personalization.json`: `wallpaper_dir`, `scaling_mode` (`crop`/`fit`/`no`/`stretch`), `slideshow_enabled`, `hidden_wallpapers`.

---

## 4. Uninstallation & Restoration
Restore your previous `~/.config` from any backup created by the deploy script:
```bash
./scripts/restore-pixel-niri.sh ~/.config-backup-pixel-YYYYMMDD-HHMMSS
```
Optionally remove `~/.config/pixel-niri/`, `~/.local/state/pixel-niri/`, `~/.cache/pixel-niri/`, and `pixel-*` binaries in `~/.config/scripts/`.

---

## 5. Troubleshooting & Known Limitations
- **Night Light unavailable**: Install `wlsunset` or `gammastep` (`wlr-gamma-control-unstable-v1` is required on Niri).
- **Weather unconfigured**: By design, no location is hardcoded. Set a city in **Pixel Settings → Widgets** or `widgets.json`.
- **Mako required for notifications**: `pixel-notifications` delegates D-Bus notification ownership to `mako`; ensure `mako` is running in your Niri session.
- **Headless / non-Wayland environments**: `pixel-dock`, `pixel-quick-settings`, `pixel-widgets`, and `pixel-notifications` require a Wayland compositor supporting `wlr-layer-shell` (such as Niri).
