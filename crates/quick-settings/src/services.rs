use crate::backlight::{self, Backlight};
use crate::pulse::Pulse;
use gtk::{gio, glib, prelude::*};
use libpulse_binding::volume::Volume;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiNetwork {
    pub in_use: bool,
    pub ssid: String,
    pub signal: u8,
    pub secured: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiState {
    pub available: bool,
    pub enabled: bool,
    pub active_ssid: Option<String>,
    pub networks: Vec<WifiNetwork>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtDevice {
    pub path: String,
    pub name: String,
    pub connected: bool,
    pub paired: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtState {
    pub available: bool,
    pub powered: bool,
    pub devices: Vec<BtDevice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaPlayerInfo {
    pub bus_name: String,
    pub label: String,
    pub title: String,
    pub artist: String,
    pub status: String,
    pub art_path: Option<PathBuf>,
    pub can_next: bool,
    pub can_prev: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SinkInfo {
    pub name: String,
    pub description: String,
    pub is_default: bool,
}

pub fn parse_nmcli_wifi_list(output: &str) -> (Option<String>, Vec<WifiNetwork>) {
    let mut active = None;
    let mut seen = HashMap::<String, WifiNetwork>::new();
    for line in output.lines() {
        let parts: Vec<&str> = line.splitn(4, ':').collect();
        if parts.len() < 4 {
            continue;
        }
        let in_use = parts[0].trim() == "*";
        let ssid = parts[1].trim().to_string();
        if ssid.is_empty() {
            continue;
        }
        let signal = parts[2].trim().parse::<u8>().unwrap_or(0);
        let secured = !parts[3].trim().is_empty() && parts[3].trim() != "--";
        if in_use && active.is_none() {
            active = Some(ssid.clone());
        }
        seen.entry(ssid.clone())
            .and_modify(|existing| {
                existing.in_use |= in_use;
                if signal > existing.signal {
                    existing.signal = signal;
                }
            })
            .or_insert(WifiNetwork {
                in_use,
                ssid,
                signal,
                secured,
            });
    }
    let mut networks: Vec<_> = seen.into_values().collect();
    networks.sort_by(|a, b| b.in_use.cmp(&a.in_use).then(b.signal.cmp(&a.signal)));
    (active, networks)
}

pub fn read_wifi_state_rescan(rescan: bool) -> WifiState {
    let Ok(radio) = Command::new("nmcli").args(["radio", "wifi"]).output() else {
        return WifiState {
            available: false,
            enabled: false,
            active_ssid: None,
            networks: Vec::new(),
        };
    };
    if !radio.status.success() {
        return WifiState {
            available: false,
            enabled: false,
            active_ssid: None,
            networks: Vec::new(),
        };
    }
    let enabled = String::from_utf8_lossy(&radio.stdout).trim() == "enabled";
    if !enabled {
        return WifiState {
            available: true,
            enabled: false,
            active_ssid: None,
            networks: Vec::new(),
        };
    }
    let rescan_arg = if rescan { "yes" } else { "no" };
    let list_out = Command::new("nmcli")
        .args(["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "dev", "wifi", "list", "--rescan", rescan_arg])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let (active_ssid, networks) = parse_nmcli_wifi_list(&list_out);
    WifiState {
        available: true,
        enabled: true,
        active_ssid,
        networks,
    }
}

pub fn read_wifi_state() -> WifiState {
    read_wifi_state_rescan(false)
}

pub fn has_saved_wifi_profile(ssid: &str) -> bool {
    Command::new("nmcli")
        .args(["-t", "-f", "NAME", "connection", "show"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .is_some_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .any(|l| l.trim() == ssid)
        })
}

pub fn set_wifi_enabled(enabled: bool) -> Result<(), String> {
    let state = if enabled { "on" } else { "off" };
    let out = Command::new("nmcli")
        .args(["radio", "wifi", state])
        .output()
        .map_err(|e| format!("NetworkManager unavailable: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn connect_wifi(ssid: &str, password: Option<&str>) -> Result<(), String> {
    let mut cmd = Command::new("nmcli");
    cmd.args(["dev", "wifi", "connect", ssid]);
    if let Some(pw) = password.filter(|p| !p.is_empty()) {
        cmd.args(["password", pw]);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("Failed to run nmcli: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err_msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if err_msg.is_empty() {
            Err(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            Err(err_msg)
        }
    }
}

pub fn disconnect_wifi() -> Result<(), String> {
    let out = Command::new("nmcli")
        .args(["-t", "-f", "DEVICE,TYPE,STATE", "dev", "status"])
        .output()
        .map_err(|e| format!("Failed to query devices: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let iface = stdout
        .lines()
        .filter_map(|line| {
            let p: Vec<&str> = line.split(':').collect();
            (p.len() >= 3 && p[1] == "wifi" && p[2] == "connected").then_some(p[0])
        })
        .next()
        .ok_or_else(|| "No active Wi-Fi interface".to_string())?;
    let disc = Command::new("nmcli")
        .args(["dev", "disconnect", iface])
        .output()
        .map_err(|e| format!("Failed to disconnect: {e}"))?;
    if disc.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&disc.stderr).trim().to_string())
    }
}

pub async fn read_bt_state() -> BtState {
    let Ok(conn) = gio::bus_get_future(gio::BusType::System).await else {
        return BtState {
            available: false,
            powered: false,
            devices: Vec::new(),
        };
    };
    let Ok(reply) = conn
        .call_future(
            Some("org.bluez"),
            "/",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            None,
            None,
            gio::DBusCallFlags::NONE,
            1500,
        )
        .await
    else {
        return BtState {
            available: false,
            powered: false,
            devices: Vec::new(),
        };
    };

    type Managed = HashMap<String, HashMap<String, HashMap<String, glib::Variant>>>;
    let Some((objects,)) = reply.get::<(Managed,)>() else {
        return BtState {
            available: false,
            powered: false,
            devices: Vec::new(),
        };
    };

    let mut available = false;
    let mut powered = false;
    let mut devices = Vec::new();

    for (path, ifaces) in objects {
        if let Some(adapter) = ifaces.get("org.bluez.Adapter1") {
            available = true;
            if adapter.get("Powered").and_then(|v| v.get::<bool>()) == Some(true) {
                powered = true;
            }
        }
        if let Some(dev) = ifaces.get("org.bluez.Device1") {
            let paired = dev.get("Paired").and_then(|v| v.get::<bool>()).unwrap_or(false);
            let connected = dev.get("Connected").and_then(|v| v.get::<bool>()).unwrap_or(false);
            let named = dev
                .get("Name")
                .or_else(|| dev.get("Alias"))
                .and_then(|v| v.str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            // Show all paired/connected devices, plus named newly discovered devices.
            if !paired && !connected && named.is_none() {
                continue;
            }
            let name = dev
                .get("Alias")
                .or_else(|| dev.get("Name"))
                .and_then(|v| v.str())
                .unwrap_or("Bluetooth Device")
                .to_string();
            devices.push(BtDevice {
                path,
                name,
                connected,
                paired,
            });
        }
    }
    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then(b.paired.cmp(&a.paired))
            .then(a.name.cmp(&b.name))
    });
    BtState {
        available,
        powered,
        devices,
    }
}

async fn bt_adapter_path(conn: &gio::DBusConnection) -> String {
    if let Ok(reply) = conn
        .call_future(
            Some("org.bluez"),
            "/",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            None,
            None,
            gio::DBusCallFlags::NONE,
            1000,
        )
        .await
    {
        type Managed = HashMap<String, HashMap<String, HashMap<String, glib::Variant>>>;
        if let Some((objects,)) = reply.get::<(Managed,)>()
            && let Some((path, _)) = objects
                .into_iter()
                .find(|(_, ifaces)| ifaces.contains_key("org.bluez.Adapter1"))
        {
            return path;
        }
    }
    String::from("/org/bluez/hci0")
}

pub async fn set_bt_powered(powered: bool) -> Result<(), String> {
    let conn = gio::bus_get_future(gio::BusType::System)
        .await
        .map_err(|e| e.to_string())?;
    let adapter_path = bt_adapter_path(&conn).await;
    conn.call_future(
        Some("org.bluez"),
        &adapter_path,
        "org.freedesktop.DBus.Properties",
        "Set",
        Some(&("org.bluez.Adapter1", "Powered", powered.to_variant()).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        2000,
    )
    .await
    .map_err(|e| format!("Bluetooth toggle failed: {e}"))?;
    Ok(())
}

pub async fn set_bt_discovery(start: bool) -> Result<(), String> {
    let conn = gio::bus_get_future(gio::BusType::System)
        .await
        .map_err(|e| e.to_string())?;
    let adapter_path = bt_adapter_path(&conn).await;
    let method = if start { "StartDiscovery" } else { "StopDiscovery" };
    let _ = conn
        .call_future(
            Some("org.bluez"),
            &adapter_path,
            "org.bluez.Adapter1",
            method,
            None,
            None,
            gio::DBusCallFlags::NONE,
            2000,
        )
        .await;
    Ok(())
}

pub async fn pair_and_connect_bt_device(path: &str) -> Result<(), String> {
    let conn = gio::bus_get_future(gio::BusType::System)
        .await
        .map_err(|e| e.to_string())?;
    conn.call_future(
        Some("org.bluez"),
        path,
        "org.bluez.Device1",
        "Pair",
        None,
        None,
        gio::DBusCallFlags::NONE,
        15000,
    )
    .await
    .map_err(|e| format!("Pairing failed: {e}"))?;
    let _ = conn
        .call_future(
            Some("org.bluez"),
            path,
            "org.freedesktop.DBus.Properties",
            "Set",
            Some(&("org.bluez.Device1", "Trusted", true.to_variant()).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            1500,
        )
        .await;
    conn.call_future(
        Some("org.bluez"),
        path,
        "org.bluez.Device1",
        "Connect",
        None,
        None,
        gio::DBusCallFlags::NONE,
        8000,
    )
    .await
    .map_err(|e| format!("Bluetooth Connect failed: {e}"))?;
    Ok(())
}

pub async fn toggle_bt_device(path: &str, connect: bool) -> Result<(), String> {
    let conn = gio::bus_get_future(gio::BusType::System)
        .await
        .map_err(|e| e.to_string())?;
    let method = if connect { "Connect" } else { "Disconnect" };
    if let Err(e) = conn
        .call_future(
            Some("org.bluez"),
            path,
            "org.bluez.Device1",
            method,
            None,
            None,
            gio::DBusCallFlags::NONE,
            5000,
        )
        .await
    {
        let msg = e.to_string();
        if connect && (msg.contains("br-connection-unknown") || msg.contains("NotAvailable")) {
            return Ok(());
        }
        return Err(format!("Bluetooth {method} failed: {msg}"));
    }
    Ok(())
}

pub async fn read_power_profile() -> Option<String> {
    let conn = gio::bus_get_future(gio::BusType::System).await.ok()?;
    let reply = conn
        .call_future(
            Some("org.freedesktop.UPower.PowerProfiles"),
            "/org/freedesktop/UPower/PowerProfiles",
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&("org.freedesktop.UPower.PowerProfiles", "ActiveProfile").to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            1000,
        )
        .await
        .ok()?;
    let (variant,) = reply.get::<(glib::Variant,)>()?;
    variant.str().map(str::to_owned)
}

pub async fn set_power_profile(profile: &str) -> Result<(), String> {
    let conn = gio::bus_get_future(gio::BusType::System)
        .await
        .map_err(|e| e.to_string())?;
    conn.call_future(
        Some("org.freedesktop.UPower.PowerProfiles"),
        "/org/freedesktop/UPower/PowerProfiles",
        "org.freedesktop.DBus.Properties",
        "Set",
        Some(
            &(
                "org.freedesktop.UPower.PowerProfiles",
                "ActiveProfile",
                profile.to_variant(),
            )
                .to_variant(),
        ),
        None,
        gio::DBusCallFlags::NONE,
        1500,
    )
    .await
    .map_err(|e| format!("Power profile change failed: {e}"))?;
    Ok(())
}

pub fn read_dnd() -> Option<bool> {
    let out = Command::new("makoctl").arg("mode").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Some(text.lines().any(|line| line.trim() == "do-not-disturb"))
}

pub fn set_dnd(enabled: bool) -> Result<(), String> {
    let flag = if enabled { "-a" } else { "-r" };
    let out = Command::new("makoctl")
        .args(["mode", flag, "do-not-disturb"])
        .output()
        .map_err(|e| format!("makoctl unavailable: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn night_light_tool() -> Option<&'static str> {
    if glib::find_program_in_path("wlsunset").is_some() {
        Some("wlsunset")
    } else if glib::find_program_in_path("gammastep").is_some() {
        Some("gammastep")
    } else {
        None
    }
}

pub fn read_night_light_active() -> bool {
    let Ok(out) = Command::new("pgrep").args(["-x", "wlsunset"]).output() else {
        return false;
    };
    if out.status.success() {
        return true;
    }
    Command::new("pgrep")
        .args(["-x", "gammastep"])
        .output()
        .is_ok_and(|o| o.status.success())
}

pub fn set_night_light(enabled: bool, temp_kelvin: u32) -> Result<(), String> {
    let Some(tool) = night_light_tool() else {
        return Err("Install wlsunset or gammastep for Night Light".into());
    };
    let _ = Command::new("pkill").args(["-x", tool]).status();
    if !enabled {
        return Ok(());
    }
    let temp = temp_kelvin.clamp(2500, 6500);
    let mut cmd = Command::new(tool);
    if tool == "wlsunset" {
        cmd.args(["-t", &temp.to_string(), "-T", &(temp + 1).to_string()]);
    } else {
        cmd.args(["-O", &temp.to_string()]);
    }
    cmd.spawn()
        .map_err(|e| format!("Failed to start {tool}: {e}"))?;
    Ok(())
}

pub fn read_backlight_percent() -> Option<(Backlight, f64)> {
    let root = std::env::var_os("BACKLIGHT_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/sys/class/backlight"));
    let light = backlight::find(&root)?;
    let pct = (f64::from(light.current) * 100.0 / f64::from(light.maximum)).clamp(1.0, 100.0);
    Some((light, pct))
}

pub async fn write_backlight_percent(light: &Backlight, percent: f64) -> Result<(), String> {
    let val = ((percent.clamp(1.0, 100.0) / 100.0 * f64::from(light.maximum)).round() as u32)
        .clamp(1, light.maximum.max(1));
    backlight::write(light, val)
        .await
        .map_err(|e| format!("Brightness error: {e}"))
}

pub fn read_volume() -> Result<(f64, bool), String> {
    let mut pulse = Pulse::connect(
        "Pixel Quick Settings",
        Instant::now() + Duration::from_secs(2),
    )
    .map_err(|e| e.to_string())?;
    let dev = pulse.read(false).map_err(|e| e.to_string())?;
    let pct = (f64::from(dev.channels.avg().0) * 100.0 / f64::from(Volume::NORMAL.0)).clamp(0.0, 100.0);
    Ok((pct, dev.muted))
}

pub fn write_volume(percent: f64) -> Result<(), String> {
    let mut pulse = Pulse::connect(
        "Pixel Quick Settings",
        Instant::now() + Duration::from_secs(2),
    )
    .map_err(|e| e.to_string())?;
    let mut dev = pulse.read(false).map_err(|e| e.to_string())?;
    let raw = ((percent.clamp(0.0, 100.0) / 100.0) * f64::from(Volume::NORMAL.0)).round() as u32;
    dev.channels.set(dev.channels.len(), Volume(raw));
    pulse
        .set_sink_volume(dev.index, &dev.channels)
        .map_err(|e| e.to_string())
}

pub fn toggle_mute() -> Result<bool, String> {
    let mut pulse = Pulse::connect(
        "Pixel Quick Settings",
        Instant::now() + Duration::from_secs(2),
    )
    .map_err(|e| e.to_string())?;
    let dev = pulse.read(false).map_err(|e| e.to_string())?;
    let next = !dev.muted;
    pulse
        .set_mute(false, dev.index, next)
        .map_err(|e| e.to_string())?;
    Ok(next)
}

pub fn list_sinks() -> Vec<SinkInfo> {
    let default = Command::new("pactl")
        .arg("get-default-sink")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let Ok(out) = Command::new("pactl").args(["-f", "json", "list", "sinks"]).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let Ok(json) = serde_json::from_slice::<Vec<serde_json::Value>>(&out.stdout) else {
        return Vec::new();
    };
    json.into_iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.to_string();
            let desc = item
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or(&name)
                .to_string();
            Some(SinkInfo {
                is_default: name == default,
                name,
                description: desc,
            })
        })
        .collect()
}

pub fn set_default_sink(name: &str) -> Result<(), String> {
    let out = Command::new("pactl")
        .args(["set-default-sink", name])
        .output()
        .map_err(|e| format!("pactl failed: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub async fn list_media_players() -> Vec<MediaPlayerInfo> {
    let Ok(conn) = gio::bus_get_future(gio::BusType::Session).await else {
        return Vec::new();
    };
    let Ok(reply) = conn
        .call_future(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "ListNames",
            None,
            None,
            gio::DBusCallFlags::NONE,
            1000,
        )
        .await
    else {
        return Vec::new();
    };
    let Some((names,)) = reply.get::<(Vec<String>,)>() else {
        return Vec::new();
    };

    let mut players = Vec::new();
    for name in names
        .into_iter()
        .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
        .take(16)
    {
        let Ok(props_reply) = conn
            .call_future(
                Some(&name),
                "/org/mpris/MediaPlayer2",
                "org.freedesktop.DBus.Properties",
                "GetAll",
                Some(&("org.mpris.MediaPlayer2.Player",).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                1000,
            )
            .await
        else {
            continue;
        };
        let Some((props,)) = props_reply.get::<(HashMap<String, glib::Variant>,)>() else {
            continue;
        };
        let status = props
            .get("PlaybackStatus")
            .and_then(|v| v.str())
            .unwrap_or("Stopped")
            .to_string();
        let meta = props
            .get("Metadata")
            .and_then(|v| v.get::<HashMap<String, glib::Variant>>())
            .unwrap_or_default();
        let title = meta
            .get("xesam:title")
            .and_then(|v| v.str())
            .unwrap_or("Nothing playing")
            .to_string();
        let artist = meta
            .get("xesam:artist")
            .and_then(|v| v.get::<Vec<String>>())
            .map(|a| a.join(", "))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unknown artist".into());
        let art_path = meta
            .get("mpris:artUrl")
            .and_then(|v| v.str())
            .and_then(|u| u.strip_prefix("file://"))
            .map(PathBuf::from)
            .filter(|p| p.is_file());
        let label = name
            .strip_prefix("org.mpris.MediaPlayer2.")
            .unwrap_or(&name)
            .split('.')
            .next()
            .unwrap_or(&name)
            .to_string();

        players.push(MediaPlayerInfo {
            bus_name: name,
            label,
            title,
            artist,
            status,
            art_path,
            can_next: props.get("CanGoNext").and_then(|v| v.get::<bool>()).unwrap_or(true),
            can_prev: props.get("CanGoPrevious").and_then(|v| v.get::<bool>()).unwrap_or(true),
        });
    }
    players.sort_by(|a, b| {
        let rank = |s: &str| match s {
            "Playing" => 0,
            "Paused" => 1,
            _ => 2,
        };
        rank(&a.status).cmp(&rank(&b.status))
    });
    players
}

pub async fn media_action(bus_name: &str, method: &str) -> Result<(), String> {
    let conn = gio::bus_get_future(gio::BusType::Session)
        .await
        .map_err(|e| e.to_string())?;
    conn.call_future(
        Some(bus_name),
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
        method,
        None,
        None,
        gio::DBusCallFlags::NONE,
        1500,
    )
    .await
    .map_err(|e| format!("Media {method} failed: {e}"))?;
    Ok(())
}

pub fn run_hype_control(args: &[&str]) -> Result<String, String> {
    let home = std::env::var_os("HOME").unwrap_or_default();
    let script = Path::new(&home).join(".config/scripts/hype-control");
    let program = if script.is_file() {
        script
    } else {
        PathBuf::from("hype-control")
    };
    let out = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("hype-control failed: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn current_theme_mode() -> String {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    let path = base.join("pixel-niri/theme.json");
    if let Ok(bytes) = std::fs::read(path)
        && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
        && let Some(mode) = val.get("mode").and_then(|m| m.as_str())
    {
        return mode.to_string();
    }
    "dark".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nmcli_wifi_output_and_deduplicates_ssids() {
        let sample = "*:HomeWiFi:82:WPA2\n :HomeWiFi:45:WPA2\n :CoffeeShop:60:--\n";
        let (active, nets) = parse_nmcli_wifi_list(sample);
        assert_eq!(active.as_deref(), Some("HomeWiFi"));
        assert_eq!(nets.len(), 2);
        assert!(nets[0].in_use);
        assert_eq!(nets[0].signal, 82);
        assert!(nets[0].secured);
        assert!(!nets[1].secured);
    }
}
