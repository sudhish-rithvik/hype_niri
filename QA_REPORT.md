# Project Pixel Niri — Final QA & Testing Report

**Date:** 2026-11-30  
**Target Hardware:** 12th Gen Intel(R) Core(TM) i5-1235U (12 CPUs), 15 GiB RAM  
**Safety Compliance:** No packages installed, no `~/.config` files modified, no system services enabled/disabled, no destructive commands run.

---

## 1. Overall Project Health

**Build, Static Analysis & Unit Tests:** **PASS**  
**Live Compositor / GUI Interaction:** **NOT TESTED** (requires deploying or running inside a live Niri Wayland session; not executed to preserve the active `~/.config` and desktop).

All 9 workspace crates compile cleanly with zero Clippy warnings (`-D warnings`), Niri configuration validates cleanly, shell scripts pass syntax checks, and all automated unit tests pass.

---

## 2. Stage 1 — Build, Lint & Config Validation

| Check | Command | Result | Details |
| :--- | :--- | :--- | :--- |
| **Workspace Clippy** | `cargo clippy --workspace --all-targets -- -D warnings` | **PASS** | 0 errors, 0 warnings after QA fixes |
| **Workspace Binaries** | `cargo build --workspace --bins` | **PASS** | All binaries built cleanly |
| **Library Unit Tests** | `cargo test --workspace --lib` | **PASS** | `hype-desktop`: 97 passed, 4 ignored; `hype-install`: 58 passed; `hype-blueman-keys`: 0 tests |
| **Binary Unit Tests** | `cargo test --workspace --bins` | **PASS** | `hype-install`: 7 passed (1 ignored); `hype-notch`: 15 passed (1 ignored); `pixel-dock`: 2 passed; `pixel-notifications`: 2 passed; `pixel-quick-settings`: 2 passed; `pixel-widgets`: 3 passed; `pixel-style`: 1 passed; `pixel-settings`: 0 tests |
| **Binary `--check`** | `./target/debug/<bin> --check` | **PASS** | All 8 binaries (`hype-control`, `hype-notch`, `pixel-dock`, `pixel-quick-settings`, `pixel-widgets`, `pixel-notifications`, `pixel-style`, `pixel-settings`) exited `0` |
| **Niri Config** | `niri validate -c config/niri/config.kdl` | **PASS** | `INFO niri: config is valid` |
| **Shell Scripts** | `bash -n scripts/*.sh install.sh` | **PASS** | `bash syntax: OK` |
| **Deploy Dry-Run** | `./scripts/deploy-pixel-niri.sh --dry-run` | **PASS** | Listed all target paths without modifying `~/.config` |
| **Hardcoded Paths** | `rg -n "/home/\|/Users/\|TODO\|FIXME" ...` | **PASS** | 0 hardcoded user paths or TODOs found |

---

## 3. Stage 2 — Component-by-Component Results

| Component | Status | Verified What | What Requires Live Desktop |
| :--- | :--- | :--- | :--- |
| **Dynamic Theme Engine** (`theme.rs`) | **PASS** | Oklab/Oklch palette generation, WCAG AA `>= 4.5:1` contrast across presets, wallpaper seed extraction & `palette-cache.json`, atomic token emission (`tokens.css`, `niri-theme.kdl`, `alacritty-theme.toml`, `hyprlock-theme.conf`) | Live `gsettings` & `SIGUSR1`/`SIGUSR2` reload across running apps |
| **Top Panel** (`config/waybar/`) | **PARTIAL** | Valid JSONC & Material You token CSS; click targets wired | Live rendering of Waybar modules (`niri/workspaces`, `tray`, `network`, `bluetooth`, `battery`, `pulseaudio`) in Niri |
| **Bottom Dock** (`pixel-dock`) | **PARTIAL** | Niri `"Windows"` JSON parser & app merging unit-tested; `--check` passes | Live `EventStream` focus tracking; **auto-hide is not implemented** (dock uses `exclusive_zone = 68`) |
| **Quick Settings** (`pixel-quick-settings`) | **PARTIAL** | `nmcli` Wi-Fi parser & `backlight` unit-tested; `--check` passes; real D-Bus/Pulse/UPower/Mako code compiled | Live interactive toggling of Wi-Fi, BlueZ, Night Light, sliders, and MPRIS inside Niri |
| **Widgets** (`pixel-widgets`) | **PARTIAL** | Unconfigured weather test, `.ics` parser, `/proc/stat` & `/proc/meminfo` & `statvfs` tests pass; `--check` passes | Live `Layer::Bottom` desktop rendering & `wttr`/`open-meteo` network fetch |
| **Launcher** (`hype-control app-launcher`) | **PARTIAL** | Recent history persistence unit-tested; `dialog::app_search` tests pass; Material You CSS compiled | Interactive keyboard navigation (`Up`/`Down`/`Enter`/`Esc`) & app launching in Wayland |
| **Notifications & Media** (`pixel-notifications`) | **PARTIAL** | Mako JSON parser, app grouping, & duration formatter unit-tested; `mako`/`makoctl` present; `--check` passes | Live Mako toast popups, `makoctl invoke`/`dismiss`, and live MPRIS playback (VLC/Firefox/Chromium) |
| **Wallpaper & Style** (`pixel-style` + `wallpaper.rs`) | **PARTIAL** | Non-destructive gallery hide test passes; `--check` passes; `awww` IPC compiles | Live `awww` wallpaper transitions & `FileDialog` import |
| **Unified Settings** (`pixel-settings`) | **PARTIAL** | `--check` passes; builds cleanly with 0 warnings; writes `widgets.json` & calls `hype-control theme` | Interactive 8-tab navigation & Niri `"Outputs"` display listing |

---

## 4. Stage 3 — Integration Checks

- **Shared Design Tokens (`PASS` static / `NOT TESTED` live):** All GTK4 apps, Waybar, and Mako reference [config/gtk/tokens.css](file:///home/rithvik/documents/GitHub/desktop_niri/config/gtk/tokens.css) and runtime `~/.config/pixel-niri/tokens.css`.
- **Wallpaper → Theme Sync (`PASS` isolated):** `wallpaper.rs` calls `theme::regenerate_for_wallpaper`, and `theme::save_and_emit` updates all generated files + signals `pixel-dock`, `pixel-widgets`, `waybar`, and `mako`.
- **Service Unavailability (`PASS` static):** Quick Settings marks Wi-Fi, Bluetooth, PowerProfiles, DND, and Night Light as `Unavailable` when backends are absent; Widgets show `"Weather unconfigured"` / `"No upcoming events"` without fabricating data.

---

## 5. Stage 4 — Performance Measurements & Methodology

**Methodology:** Measured on the host machine (`12th Gen Intel(R) Core(TM) i5-1235U`, `15 GiB` RAM) using isolated temporary `XDG_CONFIG_HOME` / `XDG_CACHE_HOME` directories and `PIXEL_NIRI_NO_GSETTINGS=1` against debug binaries (`target/debug/`).

| Metric | Measured Result | Notes |
| :--- | :--- | :--- |
| **Wallpaper preview (uncached)** | **5181.6 ms** | Full decode + `64×64` downsample of `wallpapers/wallpaperflare.com_wallpaper.jpg` (debug build, unoptimized) |
| **Wallpaper preview (cached)** | **38.2 ms** | Cache hit from `palette-cache.json` (**135× faster**) |
| **Theme mode switch + emit** | **54.0 ms** | `hype-control theme set-mode light` writing `theme.json` + CSS/KDL/TOML/Hyprlock |
| **Idle CPU / RAM (live session)** | **NOT TESTED** | Requires running inside an active Niri Wayland session (not launched to avoid altering live desktop) |
| **Startup / App launch time** | **NOT TESTED** | Requires live Niri session with `--release` binaries |

---

## 6. Bugs Found & Severity

| # | Severity | Description | Status |
| :--- | :--- | :--- | :--- |
| 1 | Low | `clippy::needless_lifetimes` in `crates/notifications/src/mako.rs` | **Fixed** during QA |
| 2 | Low | `clippy::collapsible_if` in `crates/widgets/src/sysinfo.rs` | **Fixed** during QA |
| 3 | Low | Unused `serde` dependency in `crates/settings/Cargo.toml` | **Fixed** during QA |
| 4 | Low | Deprecated `WidgetExt::style_context` in `crates/personalization/src/main.rs` | **Fixed** during QA (replaced with `gtk::DrawingArea`) |
| 5 | Medium | `pixel-dock` auto-hide on hover is not implemented (always reserves `68px` bottom exclusive zone) | **Open** (documented) |
| 6 | Low | Root `README.md` still reflects original Hype Niri branding; Pixel Niri docs live in `docs/pixel-niri-guide.md` | **Open** (documented) |

---

## 7. Fixes Recommended Before Deployment

1. Build release binaries (`cargo build --release --workspace --bins`) via `./scripts/deploy-pixel-niri.sh` so wallpaper decoding and UI startup run with LTO & `-O3` optimizations rather than debug timings.
2. Run `hype-control theme apply` immediately after deployment so `~/.config/pixel-niri/tokens.css` exists for Waybar and GTK4 `@import` rules.
3. Optionally install `wlsunset` if you want Night Light support in Quick Settings, and configure your city in **Pixel Settings → Widgets** for weather.

---

## 8. Exact Manual Testing Steps (Live Niri Session)

After running `./scripts/deploy-pixel-niri.sh` and logging into Niri:
1. **Top Panel & Dock:** Verify Waybar renders at the top, click workspace pills `1`/`2`/`3` to switch workspaces, click dock icons to launch/focus windows, and confirm `Super+A` opens Pixel Launcher.
2. **Quick Settings (`Super+Shift+Q`):** Toggle Wi-Fi, Bluetooth, Dark/Light Mode, Battery Saver, Do Not Disturb, and adjust Brightness/Volume sliders; press `Esc` and click outside to verify dismissal.
3. **Notification Centre (`Super+Shift+N`):** Run `notify-send "Test" "Hello Pixel Niri"`, open the shade, verify grouping, expand body, dismiss, and check History.
4. **Media Player:** Play audio/video in Firefox, Chromium, or VLC and verify album art, progress bar, Play/Pause, Next/Prev in both Quick Settings and Notification Centre.
5. **Wallpaper & Style (`Super+Shift+W`) & Settings (`Super+I`):** Preview a wallpaper, apply it, and confirm Top Panel, Dock, Widgets, Quick Settings, and GTK4 apps update colours together; measure idle RSS with `ps -C waybar,pixel-dock,pixel-widgets -o comm,rss,%cpu`.
