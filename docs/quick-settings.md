# Project Pixel Niri — Quick Settings & Control Centre

`pixel-quick-settings` (`crates/quick-settings`) is a single-instance GTK4 + `gtk4-layer-shell` Control Centre (`dev.pixel_niri.QuickSettings`) anchored to the top-right corner of the desktop.

## Triggers & Interactions
- **Open / Toggle**: Click the settings gear in the Pixel Top Bar or press `Super+Shift+Q`.
- **Close**: Press `Esc`, click the close button, or click outside the floating card.
- **Navigation**: Click the `>` chevron on **Internet** or **Bluetooth** to expand the inline sub-page; press `Esc` or the back arrow to return.

## Real System Integrations & Error Handling
| Control | Backend | Graceful Degradation / Error Handling |
| :--- | :--- | :--- |
| **Internet** | `nmcli` / NetworkManager | Marks tile `Unavailable` if `nmcli` is absent; shows inline error banner if connect/disconnect fails |
| **Bluetooth** | `org.bluez` D-Bus (`ObjectManager`, `Adapter1`, `Device1`) | Marks tile `Unavailable` if BlueZ is absent/stopped; surfaces D-Bus errors in banner |
| **Battery Saver** | `org.freedesktop.UPower.PowerProfiles` D-Bus | Marks tile `Unavailable` if `power-profiles-daemon` is not running |
| **Do Not Disturb** | `makoctl mode` (`do-not-disturb`) | Marks tile `Unavailable` if Mako is not active |
| **Dark Mode** | `hype-control theme set-mode` (`light`/`dark`/`auto`) | Reloads `tokens.css` live and signals `pixel-dock` (`SIGUSR1`) |
| **Night Light** | `wlsunset` / `gammastep` (`wlr-gamma-control`) | Marks tile `Unavailable` if neither tool is installed |
| **Brightness** | `sysfs` (`/sys/class/backlight`) + `logind` `SetBrightness` | Hides slider if no backlight exists; surfaces permission errors in banner |
| **Volume & Output** | PipeWire/PulseAudio (`libpulse-binding`) + `pactl` | Supports mute/unmute and cycling output sinks when multiple exist |
| **Media Player** | `org.mpris.MediaPlayer2.Player` D-Bus | Hides card when no player is active; supports multi-player switching and album art |
| **Power / Session** | `hype-control lock-screen`, `systemctl {suspend,reboot,poweroff}` | Direct systemd/logind session actions |
