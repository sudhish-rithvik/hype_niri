#[path = "../../native/src/backlight.rs"]
mod backlight;
#[allow(dead_code)]
#[path = "../../native/src/pulse.rs"]
mod pulse;
mod services;

use gtk::{gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{cell::RefCell, fs, path::PathBuf, rc::Rc, time::Duration};

fn runtime_tokens_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        });
    base.join("pixel-niri/tokens.css")
}

fn load_styles(runtime_provider: &gtk::CssProvider) -> Result<(), String> {
    let display = gdk::Display::default().ok_or("No GDK display")?;
    let defaults = gtk::CssProvider::new();
    defaults.load_from_string(include_str!("../../../config/gtk/tokens.css"));
    gtk::style_context_add_provider_for_display(
        &display,
        &defaults,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    if let Ok(custom) = fs::read_to_string(runtime_tokens_path()) {
        runtime_provider.load_from_string(&custom);
    }
    gtk::style_context_add_provider_for_display(
        &display,
        runtime_provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
    );
    let qs_css = gtk::CssProvider::new();
    let errors = Rc::new(RefCell::new(Vec::new()));
    let found = errors.clone();
    qs_css.connect_parsing_error(move |_, _, error| {
        found.borrow_mut().push(error.to_string());
    });
    qs_css.load_from_string(include_str!("../style.css"));
    if !errors.borrow().is_empty() {
        return Err(errors.borrow().join("\n"));
    }
    gtk::style_context_add_provider_for_display(
        &display,
        &qs_css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 2,
    );
    Ok(())
}

struct TileWidgets {
    container: gtk::Box,
    main_btn: gtk::Button,
    subtitle: gtk::Label,
    chevron: Option<gtk::Button>,
}

fn make_tile(icon_name: &str, title_text: &str, has_subpage: bool) -> TileWidgets {
    let container = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    container.add_css_class("qs-tile");
    container.set_hexpand(true);

    let main_btn = gtk::Button::new();
    main_btn.add_css_class("qs-tile-btn");
    main_btn.set_hexpand(true);

    let inner = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let icon = gtk::Image::from_icon_name(icon_name);
    icon.set_pixel_size(18);
    let labels = gtk::Box::new(gtk::Orientation::Vertical, 1);
    labels.set_valign(gtk::Align::Center);
    let title = gtk::Label::new(Some(title_text));
    title.add_css_class("qs-tile-title");
    title.set_xalign(0.0);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let subtitle = gtk::Label::new(Some("..."));
    subtitle.add_css_class("qs-tile-sub");
    subtitle.set_xalign(0.0);
    subtitle.set_ellipsize(gtk::pango::EllipsizeMode::End);
    labels.append(&title);
    labels.append(&subtitle);
    inner.append(&icon);
    inner.append(&labels);
    main_btn.set_child(Some(&inner));
    container.append(&main_btn);

    let chevron = if has_subpage {
        let btn = gtk::Button::from_icon_name("go-next-symbolic");
        btn.add_css_class("qs-tile-chevron");
        btn.set_valign(gtk::Align::Center);
        container.append(&btn);
        Some(btn)
    } else {
        None
    };

    TileWidgets {
        container,
        main_btn,
        subtitle,
        chevron,
    }
}

fn set_tile_state(tile: &TileWidgets, active: bool, available: bool, sub: &str) {
    tile.subtitle.set_text(sub);
    if active {
        tile.container.add_css_class("active");
    } else {
        tile.container.remove_css_class("active");
    }
    if available {
        tile.container.remove_css_class("unavailable");
    } else {
        tile.container.add_css_class("unavailable");
    }
    tile.main_btn.set_sensitive(available);
    if let Some(chev) = &tile.chevron {
        chev.set_sensitive(available);
    }
}

struct AppState {
    window: gtk::ApplicationWindow,
    runtime_provider: gtk::CssProvider,
    stack: gtk::Stack,
    error_box: gtk::Box,
    error_label: gtk::Label,
    time_label: gtk::Label,
    date_label: gtk::Label,
    wifi_tile: TileWidgets,
    bt_tile: TileWidgets,
    saver_tile: TileWidgets,
    power_segs: Vec<(&'static str, gtk::Button)>,
    dnd_tile: TileWidgets,
    theme_tile: TileWidgets,
    night_tile: TileWidgets,
    bright_row: gtk::Box,
    bright_scale: gtk::Scale,
    bright_pct: gtk::Label,
    vol_scale: gtk::Scale,
    vol_pct: gtk::Label,
    vol_btn: gtk::Button,
    syncing_sliders: std::cell::Cell<bool>,
    media_box: gtk::Box,
    media_art: gtk::Image,
    media_title: gtk::Label,
    media_artist: gtk::Label,
    media_play: gtk::Button,
    media_prev: gtk::Button,
    media_next: gtk::Button,
    media_player_btn: gtk::Button,
    selected_player: RefCell<Option<String>>,
    wifi_list: gtk::Box,
    wifi_switch: gtk::Switch,
    wifi_pw_box: gtk::Box,
    wifi_pw_label: gtk::Label,
    wifi_pw_entry: gtk::PasswordEntry,
    wifi_pw_ssid: RefCell<Option<String>>,
    bt_list: gtk::Box,
    bt_switch: gtk::Switch,
    night_temp: std::cell::Cell<u32>,
}

impl AppState {
    fn show_error(&self, msg: &str) {
        self.error_label.set_text(msg);
        self.error_box.set_visible(true);
    }

    fn reload_theme_css(&self) {
        if let Ok(custom) = fs::read_to_string(runtime_tokens_path()) {
            self.runtime_provider.load_from_string(&custom);
        }
    }

    fn refresh_clock(&self) {
        if let Ok(now) = glib::DateTime::now_local() {
            if let Ok(t) = now.format("%H:%M") {
                self.time_label.set_text(&t);
            }
            if let Ok(d) = now.format("%a, %b %d") {
                self.date_label.set_text(&d);
            }
        }
    }

    fn refresh_all(self: &Rc<Self>) {
        self.refresh_clock();

        // Wi-Fi
        let wifi = services::read_wifi_state();
        let wifi_sub = if !wifi.available {
            "Unavailable".into()
        } else if !wifi.enabled {
            "Off".into()
        } else {
            wifi.active_ssid.clone().unwrap_or_else(|| "Not connected".into())
        };
        set_tile_state(
            &self.wifi_tile,
            wifi.enabled && wifi.active_ssid.is_some(),
            wifi.available,
            &wifi_sub,
        );
        self.wifi_switch.set_active(wifi.enabled);
        self.populate_wifi_list(&wifi);

        // Bluetooth & Power Profile & Media (async D-Bus)
        let weak = Rc::downgrade(self);
        glib::MainContext::default().spawn_local(async move {
            let Some(this) = weak.upgrade() else { return };
            let bt = services::read_bt_state().await;
            let connected_name = bt
                .devices
                .iter()
                .find(|d| d.connected)
                .map(|d| d.name.clone());
            let bt_sub = if !bt.available {
                "Unavailable".into()
            } else if !bt.powered {
                "Off".into()
            } else {
                connected_name.unwrap_or_else(|| "On".into())
            };
            set_tile_state(&this.bt_tile, bt.powered, bt.available, &bt_sub);
            this.bt_switch.set_active(bt.powered);
            this.populate_bt_list(&bt);

            match services::read_power_profile().await {
                Some(profile) => {
                    for (key, btn) in &this.power_segs {
                        btn.set_sensitive(true);
                        if *key == profile {
                            btn.add_css_class("active");
                        } else {
                            btn.remove_css_class("active");
                        }
                    }
                }
                None => {
                    for (_, btn) in &this.power_segs {
                        btn.set_sensitive(false);
                        btn.remove_css_class("active");
                    }
                }
            }

            let players = services::list_media_players().await;
            this.update_media(&players);
        });

        // DND
        match services::read_dnd() {
            Some(dnd) => set_tile_state(&self.dnd_tile, dnd, true, if dnd { "On" } else { "Off" }),
            None => set_tile_state(&self.dnd_tile, false, false, "Unavailable"),
        }

        // Dark/Light Mode
        let mode = services::current_theme_mode();
        let mode_label = match mode.as_str() {
            "light" => "Light",
            "auto" => "Auto",
            _ => "Dark",
        };
        set_tile_state(&self.theme_tile, mode != "light", true, mode_label);

        // Hotspot
        let hs_active = std::process::Command::new("nmcli")
            .args(["-t", "-f", "NAME", "connection", "show", "--active"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l == "Hotspot"))
            .unwrap_or(false);
        let hs_sub = if hs_active { "On" } else { "Off" };
        set_tile_state(&self.night_tile, hs_active, true, hs_sub);

        // Sliders
        self.sync_sliders();
    }

    fn sync_sliders(&self) {
        self.syncing_sliders.set(true);
        if let Some((_, pct)) = services::read_backlight_percent() {
            self.bright_row.set_visible(true);
            let rounded = pct.round();
            if (self.bright_scale.value() - rounded).abs() >= 0.5 {
                self.bright_scale.set_value(rounded);
            }
            self.bright_pct.set_text(&format!("{}%", rounded as i32));
        } else {
            self.bright_row.set_visible(false);
        }
        if let Ok((vol, muted)) = services::read_volume() {
            let rounded = vol.round();
            if (self.vol_scale.value() - rounded).abs() >= 0.5 {
                self.vol_scale.set_value(rounded);
            }
            self.vol_pct.set_text(&format!("{}%", rounded as i32));
            self.vol_btn.set_icon_name(if muted {
                "audio-volume-muted-symbolic"
            } else {
                "audio-volume-high-symbolic"
            });
        }
        self.syncing_sliders.set(false);
    }

    fn populate_wifi_list(self: &Rc<Self>, wifi: &services::WifiState) {
        while let Some(c) = self.wifi_list.first_child() {
            self.wifi_list.remove(&c);
        }
        if !wifi.enabled {
            let lbl = gtk::Label::new(Some("Wi-Fi is turned off"));
            lbl.add_css_class("qs-section-label");
            self.wifi_list.append(&lbl);
            return;
        }
        if wifi.networks.is_empty() {
            let lbl = gtk::Label::new(Some("Scanning for nearby Wi-Fi networks..."));
            lbl.add_css_class("qs-section-label");
            self.wifi_list.append(&lbl);
            return;
        }
        for net in &wifi.networks {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.add_css_class("qs-list-row");
            if net.in_use {
                row.add_css_class("connected");
            }
            let icon = gtk::Image::from_icon_name(if net.secured {
                "network-wireless-encrypted-symbolic"
            } else {
                "network-wireless-signal-excellent-symbolic"
            });
            let name = gtk::Label::new(Some(&format!("{} ({}%)", net.ssid, net.signal)));
            name.set_hexpand(true);
            name.set_xalign(0.0);
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);

            let btn = gtk::Button::with_label(if net.in_use { "Disconnect" } else { "Connect" });
            btn.add_css_class("pixel-btn-secondary");
            let weak = Rc::downgrade(self);
            let ssid = net.ssid.clone();
            let in_use = net.in_use;
            let secured = net.secured;
            btn.connect_clicked(move |_| {
                let Some(this) = weak.upgrade() else { return };
                if in_use {
                    if let Err(err) = services::disconnect_wifi() {
                        this.show_error(&err);
                    }
                    this.refresh_all();
                    return;
                }
                if secured && !services::has_saved_wifi_profile(&ssid) {
                    *this.wifi_pw_ssid.borrow_mut() = Some(ssid.clone());
                    this.wifi_pw_label.set_text(&format!("Password for {ssid}"));
                    this.wifi_pw_entry.set_text("");
                    this.wifi_pw_box.set_visible(true);
                    this.wifi_pw_entry.grab_focus();
                    return;
                }
                if let Err(err) = services::connect_wifi(&ssid, None) {
                    if secured {
                        *this.wifi_pw_ssid.borrow_mut() = Some(ssid.clone());
                        this.wifi_pw_label.set_text(&format!("Password for {ssid}"));
                        this.wifi_pw_entry.set_text("");
                        this.wifi_pw_box.set_visible(true);
                        this.wifi_pw_entry.grab_focus();
                    } else {
                        this.show_error(&err);
                    }
                }
                this.refresh_all();
            });
            row.append(&icon);
            row.append(&name);
            row.append(&btn);
            self.wifi_list.append(&row);
        }
    }

    fn populate_bt_list(self: &Rc<Self>, bt: &services::BtState) {
        while let Some(c) = self.bt_list.first_child() {
            self.bt_list.remove(&c);
        }
        if !bt.powered {
            let lbl = gtk::Label::new(Some("Bluetooth is turned off"));
            lbl.add_css_class("qs-section-label");
            self.bt_list.append(&lbl);
            return;
        }
        let paired: Vec<_> = bt.devices.iter().filter(|d| d.paired || d.connected).collect();
        let available: Vec<_> = bt.devices.iter().filter(|d| !d.paired && !d.connected).collect();

        let p_hdr = gtk::Label::new(Some("Paired devices"));
        p_hdr.add_css_class("qs-section-label");
        p_hdr.set_xalign(0.0);
        self.bt_list.append(&p_hdr);
        if paired.is_empty() {
            let empty = gtk::Label::new(Some("No paired devices"));
            empty.add_css_class("qs-tile-sub");
            empty.set_xalign(0.0);
            self.bt_list.append(&empty);
        }
        for dev in paired {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.add_css_class("qs-list-row");
            if dev.connected {
                row.add_css_class("connected");
            }
            let name = gtk::Label::new(Some(&dev.name));
            name.set_hexpand(true);
            name.set_xalign(0.0);
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);

            let btn = gtk::Button::with_label(if dev.connected { "Disconnect" } else { "Connect" });
            btn.add_css_class("pixel-btn-secondary");
            let weak = Rc::downgrade(self);
            let path = dev.path.clone();
            let target = !dev.connected;
            btn.connect_clicked(move |_| {
                let Some(this) = weak.upgrade() else { return };
                let path = path.clone();
                glib::MainContext::default().spawn_local(async move {
                    if let Err(err) = services::toggle_bt_device(&path, target).await {
                        this.show_error(&err);
                    }
                    this.refresh_all();
                });
            });
            row.append(&name);
            row.append(&btn);
            self.bt_list.append(&row);
        }

        let a_hdr = gtk::Label::new(Some("Available new devices"));
        a_hdr.add_css_class("qs-section-label");
        a_hdr.set_xalign(0.0);
        self.bt_list.append(&a_hdr);
        if available.is_empty() {
            let empty = gtk::Label::new(Some("Scanning for nearby devices..."));
            empty.add_css_class("qs-tile-sub");
            empty.set_xalign(0.0);
            self.bt_list.append(&empty);
        }
        for dev in available {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.add_css_class("qs-list-row");
            let name = gtk::Label::new(Some(&dev.name));
            name.set_hexpand(true);
            name.set_xalign(0.0);
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);

            let btn = gtk::Button::with_label("Pair");
            btn.add_css_class("pixel-btn-secondary");
            let weak = Rc::downgrade(self);
            let path = dev.path.clone();
            btn.connect_clicked(move |_| {
                let Some(this) = weak.upgrade() else { return };
                let path = path.clone();
                glib::MainContext::default().spawn_local(async move {
                    if let Err(err) = services::pair_and_connect_bt_device(&path).await {
                        this.show_error(&err);
                    }
                    this.refresh_all();
                });
            });
            row.append(&name);
            row.append(&btn);
            self.bt_list.append(&row);
        }
    }

    fn trigger_wifi_rescan(self: &Rc<Self>) {
        let (tx, rx) = std::sync::mpsc::channel::<services::WifiState>();
        std::thread::spawn(move || {
            let _ = tx.send(services::read_wifi_state_rescan(true));
        });
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(200), move || {
            if let Ok(wifi) = rx.try_recv() {
                if let Some(this) = weak.upgrade() {
                    this.populate_wifi_list(&wifi);
                }
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    fn update_media(&self, players: &[services::MediaPlayerInfo]) {
        if players.is_empty() {
            self.media_box.set_visible(false);
            return;
        }
        self.media_box.set_visible(true);
        let chosen = {
            let sel = self.selected_player.borrow();
            sel.as_ref()
                .and_then(|name| players.iter().find(|p| &p.bus_name == name))
                .unwrap_or(&players[0])
        };
        *self.selected_player.borrow_mut() = Some(chosen.bus_name.clone());
        self.media_title.set_text(&chosen.title);
        self.media_artist.set_text(&chosen.artist);
        self.media_play.set_icon_name(if chosen.status == "Playing" {
            "media-playback-pause-symbolic"
        } else {
            "media-playback-start-symbolic"
        });
        self.media_prev.set_sensitive(chosen.can_prev);
        self.media_next.set_sensitive(chosen.can_next);
        self.media_player_btn.set_visible(players.len() > 1);
        self.media_player_btn.set_label(&chosen.label);

        if let Some(art) = &chosen.art_path {
            self.media_art.set_from_file(Some(art));
        } else {
            self.media_art.set_icon_name(Some("audio-x-generic-symbolic"));
        }
    }
}

fn build_ui(app: &gtk::Application, runtime_provider: &gtk::CssProvider) -> Rc<AppState> {
    if let Err(err) = load_styles(runtime_provider) {
        eprintln!("Quick Settings style error: {err}");
    }

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Pixel Quick Settings")
        .build();
    window.set_widget_name("pixel-qs-window");
    window.init_layer_shell();
    window.set_namespace(Some("pixel-quick-settings"));
    window.set_layer(Layer::Overlay);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Right, true);
    window.set_margin(Edge::Top, 8);
    window.set_margin(Edge::Right, 10);
    window.set_keyboard_mode(KeyboardMode::OnDemand);

    let card = gtk::Box::new(gtk::Orientation::Vertical, 12);
    card.set_widget_name("pixel-qs-card");
    card.set_size_request(388, -1);

    // Header
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let clock_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    clock_box.set_hexpand(true);
    let time_label = gtk::Label::new(Some("12:00"));
    time_label.add_css_class("qs-header-time");
    time_label.set_xalign(0.0);
    let date_label = gtk::Label::new(Some("Mon, Nov 30"));
    date_label.add_css_class("qs-header-date");
    date_label.set_xalign(0.0);
    clock_box.append(&time_label);
    clock_box.append(&date_label);

    let wallpaper_btn = gtk::Button::from_icon_name("preferences-desktop-wallpaper-symbolic");
    wallpaper_btn.add_css_class("qs-circle-btn");
    wallpaper_btn.set_tooltip_text(Some("Wallpaper & Theme"));
    wallpaper_btn.connect_clicked(|_| {
        let _ = services::run_hype_control(&["wallpaper", "select"]);
    });

    let close_btn = gtk::Button::from_icon_name("window-close-symbolic");
    close_btn.add_css_class("qs-circle-btn");
    close_btn.set_tooltip_text(Some("Close (Esc)"));

    header.append(&clock_box);
    header.append(&wallpaper_btn);
    header.append(&close_btn);
    card.append(&header);

    // Error banner
    let error_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    error_box.add_css_class("qs-error-banner");
    error_box.set_visible(false);
    let error_label = gtk::Label::new(None);
    error_label.set_hexpand(true);
    error_label.set_xalign(0.0);
    error_label.set_wrap(true);
    let err_dismiss = gtk::Button::from_icon_name("window-close-symbolic");
    err_dismiss.add_css_class("qs-tile-chevron");
    let eb_weak = error_box.downgrade();
    err_dismiss.connect_clicked(move |_| {
        if let Some(b) = eb_weak.upgrade() {
            b.set_visible(false);
        }
    });
    error_box.append(&error_label);
    error_box.append(&err_dismiss);
    card.append(&error_box);

    // Stack (Main vs Internet vs Bluetooth)
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_transition_duration(180);

    let main_page = gtk::Box::new(gtk::Orientation::Vertical, 10);

    // Sliders
    let bright_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    bright_row.add_css_class("qs-slider-row");
    let bright_icon = gtk::Image::from_icon_name("display-brightness-symbolic");
    let bright_scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 1.0, 100.0, 1.0);
    bright_scale.add_css_class("qs-scale");
    bright_scale.set_hexpand(true);
    bright_scale.set_draw_value(false);
    let bright_pct = gtk::Label::new(Some("50%"));
    bright_pct.add_css_class("qs-slider-pct");
    bright_row.append(&bright_icon);
    bright_row.append(&bright_scale);
    bright_row.append(&bright_pct);
    main_page.append(&bright_row);

    let vol_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    vol_row.add_css_class("qs-slider-row");
    let vol_btn = gtk::Button::from_icon_name("audio-volume-high-symbolic");
    vol_btn.add_css_class("qs-tile-chevron");
    vol_btn.set_tooltip_text(Some("Mute / Unmute"));
    let vol_scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    vol_scale.add_css_class("qs-scale");
    vol_scale.set_hexpand(true);
    vol_scale.set_draw_value(false);
    let vol_pct = gtk::Label::new(Some("50%"));
    vol_pct.add_css_class("qs-slider-pct");
    let sink_btn = gtk::Button::from_icon_name("audio-card-symbolic");
    sink_btn.add_css_class("qs-tile-chevron");
    sink_btn.set_tooltip_text(Some("Cycle Output Device"));
    vol_row.append(&vol_btn);
    vol_row.append(&vol_scale);
    vol_row.append(&vol_pct);
    vol_row.append(&sink_btn);
    main_page.append(&vol_row);

    // 2-column Grid of Quick Settings Tiles
    let grid = gtk::Grid::new();
    grid.set_column_spacing(8);
    grid.set_row_spacing(8);
    grid.set_column_homogeneous(true);

    let wifi_tile = make_tile("network-wireless-symbolic", "Internet", true);
    let bt_tile = make_tile("bluetooth-active-symbolic", "Bluetooth", true);
    let saver_tile = make_tile("document-send-symbolic", "Bluetooth Share", false);
    let bt_share_avail = glib::find_program_in_path("blueman-sendto").is_some();
    set_tile_state(
        &saver_tile,
        false,
        bt_share_avail,
        if bt_share_avail { "Send files" } else { "Unavailable" },
    );
    let dnd_tile = make_tile("notifications-disabled-symbolic", "Do Not Disturb", false);
    let theme_tile = make_tile("weather-clear-night-symbolic", "Dark Mode", false);
    let night_tile = make_tile("network-wireless-hotspot-symbolic", "Hotspot", false);

    grid.attach(&wifi_tile.container, 0, 0, 1, 1);
    grid.attach(&bt_tile.container, 1, 0, 1, 1);
    grid.attach(&saver_tile.container, 0, 1, 1, 1);
    grid.attach(&dnd_tile.container, 1, 1, 1, 1);
    grid.attach(&theme_tile.container, 0, 2, 1, 1);
    grid.attach(&night_tile.container, 1, 2, 1, 1);
    main_page.append(&grid);

    // 3-Option Power Mode Selector (Balanced / Performance / Battery Saver)
    let power_bar = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    power_bar.add_css_class("qs-power-bar");
    power_bar.set_homogeneous(true);
    let mut power_segs: Vec<(&'static str, gtk::Button)> = Vec::new();
    for (profile_key, label) in [
        ("balanced", "Balanced"),
        ("performance", "Performance"),
        ("power-saver", "Battery Saver"),
    ] {
        let btn = gtk::Button::with_label(label);
        btn.add_css_class("qs-power-seg");
        power_bar.append(&btn);
        power_segs.push((profile_key, btn));
    }
    main_page.append(&power_bar);

    // Embedded Media Card
    let media_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    media_box.add_css_class("qs-media-card");
    let media_top = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let media_art = gtk::Image::from_icon_name("audio-x-generic-symbolic");
    media_art.add_css_class("qs-media-art");
    media_art.set_pixel_size(44);
    let media_info = gtk::Box::new(gtk::Orientation::Vertical, 2);
    media_info.set_hexpand(true);
    media_info.set_valign(gtk::Align::Center);
    let media_title = gtk::Label::new(Some("Nothing playing"));
    media_title.add_css_class("qs-media-title");
    media_title.set_xalign(0.0);
    media_title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let media_artist = gtk::Label::new(Some("Unknown artist"));
    media_artist.add_css_class("qs-media-artist");
    media_artist.set_xalign(0.0);
    media_artist.set_ellipsize(gtk::pango::EllipsizeMode::End);
    media_info.append(&media_title);
    media_info.append(&media_artist);
    let media_player_btn = gtk::Button::with_label("Player");
    media_player_btn.add_css_class("pixel-btn-secondary");
    media_player_btn.set_visible(false);
    media_top.append(&media_art);
    media_top.append(&media_info);
    media_top.append(&media_player_btn);

    let media_controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    media_controls.set_halign(gtk::Align::Center);
    let media_prev = gtk::Button::from_icon_name("media-skip-backward-symbolic");
    media_prev.add_css_class("qs-circle-btn");
    let media_play = gtk::Button::from_icon_name("media-playback-start-symbolic");
    media_play.add_css_class("qs-circle-btn");
    media_play.add_css_class("primary");
    let media_next = gtk::Button::from_icon_name("media-skip-forward-symbolic");
    media_next.add_css_class("qs-circle-btn");
    media_controls.append(&media_prev);
    media_controls.append(&media_play);
    media_controls.append(&media_next);
    media_box.append(&media_top);
    media_box.append(&media_controls);
    main_page.append(&media_box);

    // Power & Session Row
    let session_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    session_row.set_halign(gtk::Align::Center);
    for (icon_name, tip, action) in [
        ("system-lock-screen-symbolic", "Lock", "lock"),
        ("media-playback-pause-symbolic", "Suspend", "suspend"),
        ("system-reboot-symbolic", "Reboot", "reboot"),
        ("system-shutdown-symbolic", "Power Off", "poweroff"),
    ] {
        let btn = gtk::Button::from_icon_name(icon_name);
        btn.add_css_class("qs-circle-btn");
        btn.set_tooltip_text(Some(tip));
        btn.connect_clicked(move |_| match action {
            "lock" => {
                let _ = services::run_hype_control(&["lock-screen"]);
            }
            "suspend" => {
                let _ = std::process::Command::new("systemctl").arg("suspend").spawn();
            }
            "reboot" => {
                let _ = std::process::Command::new("systemctl").arg("reboot").spawn();
            }
            _ => {
                let _ = std::process::Command::new("systemctl").arg("poweroff").spawn();
            }
        });
        session_row.append(&btn);
    }
    main_page.append(&session_row);

    // Subpage: Internet
    let wifi_page = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let wifi_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let wifi_back = gtk::Button::from_icon_name("go-previous-symbolic");
    wifi_back.add_css_class("qs-circle-btn");
    let wifi_hdr_lbl = gtk::Label::new(Some("Internet"));
    wifi_hdr_lbl.add_css_class("title-large");
    wifi_hdr_lbl.set_hexpand(true);
    wifi_hdr_lbl.set_xalign(0.0);
    let wifi_scan_btn = gtk::Button::from_icon_name("view-refresh-symbolic");
    wifi_scan_btn.add_css_class("qs-circle-btn");
    wifi_scan_btn.set_tooltip_text(Some("Scan nearby Wi-Fi networks"));
    let wifi_switch = gtk::Switch::new();
    wifi_switch.set_valign(gtk::Align::Center);
    wifi_hdr.append(&wifi_back);
    wifi_hdr.append(&wifi_hdr_lbl);
    wifi_hdr.append(&wifi_scan_btn);
    wifi_hdr.append(&wifi_switch);

    let wifi_pw_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    wifi_pw_box.add_css_class("qs-list-row");
    wifi_pw_box.set_visible(false);
    let wifi_pw_label = gtk::Label::new(Some("Wi-Fi Password"));
    wifi_pw_label.set_xalign(0.0);
    let wifi_pw_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let wifi_pw_entry = gtk::PasswordEntry::new();
    wifi_pw_entry.set_show_peek_icon(true);
    wifi_pw_entry.set_hexpand(true);
    let wifi_pw_join = gtk::Button::with_label("Join");
    wifi_pw_join.add_css_class("pixel-btn-primary");
    let wifi_pw_cancel = gtk::Button::from_icon_name("window-close-symbolic");
    wifi_pw_cancel.add_css_class("qs-circle-btn");
    wifi_pw_row.append(&wifi_pw_entry);
    wifi_pw_row.append(&wifi_pw_join);
    wifi_pw_row.append(&wifi_pw_cancel);
    wifi_pw_box.append(&wifi_pw_label);
    wifi_pw_box.append(&wifi_pw_row);

    let wifi_scroll = gtk::ScrolledWindow::builder()
        .min_content_height(400)
        .vexpand(true)
        .build();
    let wifi_list = gtk::Box::new(gtk::Orientation::Vertical, 4);
    wifi_scroll.set_child(Some(&wifi_list));
    wifi_page.append(&wifi_hdr);
    wifi_page.append(&wifi_pw_box);
    wifi_page.append(&wifi_scroll);

    // Subpage: Bluetooth
    let bt_page = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let bt_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let bt_back = gtk::Button::from_icon_name("go-previous-symbolic");
    bt_back.add_css_class("qs-circle-btn");
    let bt_hdr_lbl = gtk::Label::new(Some("Bluetooth"));
    bt_hdr_lbl.add_css_class("title-large");
    bt_hdr_lbl.set_hexpand(true);
    bt_hdr_lbl.set_xalign(0.0);
    let bt_scan_btn = gtk::Button::from_icon_name("view-refresh-symbolic");
    bt_scan_btn.add_css_class("qs-circle-btn");
    bt_scan_btn.set_tooltip_text(Some("Scan for new Bluetooth devices"));
    let bt_switch = gtk::Switch::new();
    bt_switch.set_valign(gtk::Align::Center);
    bt_hdr.append(&bt_back);
    bt_hdr.append(&bt_hdr_lbl);
    bt_hdr.append(&bt_scan_btn);
    bt_hdr.append(&bt_switch);
    let bt_scroll = gtk::ScrolledWindow::builder()
        .min_content_height(400)
        .vexpand(true)
        .build();
    let bt_list = gtk::Box::new(gtk::Orientation::Vertical, 4);
    bt_scroll.set_child(Some(&bt_list));
    bt_page.append(&bt_hdr);
    bt_page.append(&bt_scroll);

    stack.add_named(&main_page, Some("main"));
    stack.add_named(&wifi_page, Some("internet"));
    stack.add_named(&bt_page, Some("bluetooth"));
    card.append(&stack);
    window.set_child(Some(&card));

    let state = Rc::new(AppState {
        window: window.clone(),
        runtime_provider: runtime_provider.clone(),
        stack: stack.clone(),
        error_box,
        error_label,
        time_label,
        date_label,
        wifi_tile,
        bt_tile,
        saver_tile,
        power_segs,
        dnd_tile,
        theme_tile,
        night_tile,
        bright_row,
        bright_scale,
        bright_pct,
        vol_scale,
        vol_pct,
        vol_btn,
        syncing_sliders: std::cell::Cell::new(false),
        media_box,
        media_art,
        media_title,
        media_artist,
        media_play,
        media_prev,
        media_next,
        media_player_btn,
        selected_player: RefCell::new(None),
        wifi_list,
        wifi_switch,
        wifi_pw_box,
        wifi_pw_label,
        wifi_pw_entry,
        wifi_pw_ssid: RefCell::new(None),
        bt_list,
        bt_switch,
        night_temp: std::cell::Cell::new(4000),
    });

    // Close handlers (Escape, close button, top-bar --toggle)
    let weak = Rc::downgrade(&state);
    close_btn.connect_clicked(move |_| {
        if let Some(s) = weak.upgrade() {
            s.window.set_visible(false);
        }
    });

    let keys = gtk::EventControllerKey::new();
    let weak = Rc::downgrade(&state);
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            if let Some(s) = weak.upgrade() {
                if s.stack.visible_child_name().as_deref() != Some("main") {
                    s.stack.set_visible_child_name("main");
                } else {
                    s.window.set_visible(false);
                }
            }
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.add_controller(keys);

    // Navigation
    let weak = Rc::downgrade(&state);
    if let Some(chev) = &state.wifi_tile.chevron {
        chev.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                s.stack.set_visible_child_name("internet");
                s.trigger_wifi_rescan();
            }
        });
    }
    let weak = Rc::downgrade(&state);
    wifi_scan_btn.connect_clicked(move |_| {
        if let Some(s) = weak.upgrade() {
            s.trigger_wifi_rescan();
        }
    });
    let weak = Rc::downgrade(&state);
    wifi_back.connect_clicked(move |_| {
        if let Some(s) = weak.upgrade() {
            s.wifi_pw_box.set_visible(false);
            s.stack.set_visible_child_name("main");
        }
    });

    // Wi-Fi password submit & cancel
    let weak = Rc::downgrade(&state);
    let submit_wifi_pw = Rc::new(move || {
        let Some(s) = weak.upgrade() else { return };
        let Some(ssid) = s.wifi_pw_ssid.borrow().clone() else { return };
        let pw = s.wifi_pw_entry.text().to_string();
        s.wifi_pw_box.set_visible(false);
        if let Err(err) = services::connect_wifi(&ssid, Some(&pw)) {
            s.show_error(&err);
        }
        s.refresh_all();
    });
    let submit_c = submit_wifi_pw.clone();
    state.wifi_pw_entry.connect_activate(move |_| submit_c());
    let submit_c = submit_wifi_pw.clone();
    wifi_pw_join.connect_clicked(move |_| submit_c());
    let weak = Rc::downgrade(&state);
    wifi_pw_cancel.connect_clicked(move |_| {
        if let Some(s) = weak.upgrade() {
            s.wifi_pw_box.set_visible(false);
        }
    });

    let weak = Rc::downgrade(&state);
    if let Some(chev) = &state.bt_tile.chevron {
        chev.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                s.stack.set_visible_child_name("bluetooth");
                glib::MainContext::default().spawn_local(async move {
                    let _ = services::set_bt_discovery(true).await;
                    let bt = services::read_bt_state().await;
                    s.populate_bt_list(&bt);
                });
            }
        });
    }
    let weak = Rc::downgrade(&state);
    bt_scan_btn.connect_clicked(move |_| {
        if let Some(s) = weak.upgrade() {
            glib::MainContext::default().spawn_local(async move {
                let _ = services::set_bt_discovery(true).await;
                let bt = services::read_bt_state().await;
                s.populate_bt_list(&bt);
            });
        }
    });
    let weak = Rc::downgrade(&state);
    bt_back.connect_clicked(move |_| {
        if let Some(s) = weak.upgrade() {
            s.stack.set_visible_child_name("main");
            glib::MainContext::default().spawn_local(async {
                let _ = services::set_bt_discovery(false).await;
            });
        }
    });

    // Tile actions
    let weak = Rc::downgrade(&state);
    state.wifi_tile.main_btn.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        let current = services::read_wifi_state().enabled;
        if let Err(err) = services::set_wifi_enabled(!current) {
            s.show_error(&err);
        }
        s.refresh_all();
    });

    let weak = Rc::downgrade(&state);
    state.wifi_switch.connect_state_set(move |_, enabled| {
        if let Some(s) = weak.upgrade()
            && services::read_wifi_state().enabled != enabled
            && let Err(err) = services::set_wifi_enabled(enabled)
        {
            s.show_error(&err);
        }
        glib::Propagation::Proceed
    });

    let weak = Rc::downgrade(&state);
    state.bt_tile.main_btn.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        glib::MainContext::default().spawn_local(async move {
            let st = services::read_bt_state().await;
            if let Err(err) = services::set_bt_powered(!st.powered).await {
                s.show_error(&err);
            }
            s.refresh_all();
        });
    });

    let weak = Rc::downgrade(&state);
    state.saver_tile.main_btn.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        if let Err(err) = std::process::Command::new("blueman-sendto").spawn() {
            s.show_error(&format!("Bluetooth Share failed: {err}"));
        } else {
            s.window.set_visible(false);
        }
    });

    for (profile_key, btn) in &state.power_segs {
        let weak = Rc::downgrade(&state);
        let key = *profile_key;
        btn.connect_clicked(move |_| {
            let Some(s) = weak.upgrade() else { return };
            glib::MainContext::default().spawn_local(async move {
                if let Err(err) = services::set_power_profile(key).await {
                    s.show_error(&err);
                }
                s.refresh_all();
            });
        });
    }

    let weak = Rc::downgrade(&state);
    state.dnd_tile.main_btn.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        let current = services::read_dnd().unwrap_or(false);
        if let Err(err) = services::set_dnd(!current) {
            s.show_error(&err);
        }
        s.refresh_all();
    });

    let weak = Rc::downgrade(&state);
    state.theme_tile.main_btn.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        let next = match services::current_theme_mode().as_str() {
            "dark" => "light",
            "light" => "auto",
            _ => "dark",
        };
        if let Err(err) = services::run_hype_control(&["theme", "set-mode", next]) {
            s.show_error(&err);
        } else {
            s.reload_theme_css();
            let _ = std::process::Command::new("pkill")
                .args(["-USR1", "pixel-dock"])
                .status();
        }
        s.refresh_all();
    });

    let weak = Rc::downgrade(&state);
    state.night_tile.main_btn.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        let active = std::process::Command::new("nmcli")
            .args(["-t", "-f", "NAME", "connection", "show", "--active"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l == "Hotspot"))
            .unwrap_or(false);
        let res = if active {
            std::process::Command::new("nmcli")
                .args(["connection", "down", "Hotspot"])
                .output()
        } else {
            std::process::Command::new("nmcli")
                .args(["device", "wifi", "hotspot", "ssid", "PixelHotspot"])
                .output()
        };
        if let Ok(out) = res {
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if !err.is_empty() {
                    s.show_error(&err);
                }
            }
        }
        s.refresh_all();
    });

    // Sliders
    let weak = Rc::downgrade(&state);
    state.bright_scale.connect_value_changed(move |scale| {
        let Some(s) = weak.upgrade() else { return };
        if s.syncing_sliders.get() {
            return;
        }
        let val = scale.value();
        s.bright_pct.set_text(&format!("{}%", val.round() as i32));
        if let Some((light, _)) = services::read_backlight_percent() {
            glib::MainContext::default().spawn_local(async move {
                if let Err(err) = services::write_backlight_percent(&light, val).await {
                    s.show_error(&err);
                }
            });
        }
    });

    let weak = Rc::downgrade(&state);
    state.vol_scale.connect_value_changed(move |scale| {
        let Some(s) = weak.upgrade() else { return };
        if s.syncing_sliders.get() {
            return;
        }
        let val = scale.value();
        s.vol_pct.set_text(&format!("{}%", val.round() as i32));
        if let Err(err) = services::write_volume(val) {
            s.show_error(&err);
        }
    });

    let weak = Rc::downgrade(&state);
    state.vol_btn.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        if let Err(err) = services::toggle_mute() {
            s.show_error(&err);
        }
        s.refresh_all();
    });

    let weak = Rc::downgrade(&state);
    sink_btn.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        let sinks = services::list_sinks();
        if sinks.len() > 1
            && let Some(idx) = sinks.iter().position(|x| x.is_default)
        {
            let next = &sinks[(idx + 1) % sinks.len()];
            if let Err(err) = services::set_default_sink(&next.name) {
                s.show_error(&err);
            }
            s.refresh_all();
        }
    });

    // Media controls
    for (btn, method) in [
        (&state.media_prev, "Previous"),
        (&state.media_play, "PlayPause"),
        (&state.media_next, "Next"),
    ] {
        let weak = Rc::downgrade(&state);
        btn.connect_clicked(move |_| {
            let Some(s) = weak.upgrade() else { return };
            let Some(bus) = s.selected_player.borrow().clone() else { return };
            glib::MainContext::default().spawn_local(async move {
                if let Err(err) = services::media_action(&bus, method).await {
                    s.show_error(&err);
                }
                s.refresh_all();
            });
        });
    }

    let weak = Rc::downgrade(&state);
    state.media_player_btn.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        glib::MainContext::default().spawn_local(async move {
            let players = services::list_media_players().await;
            if players.len() > 1 {
                let cur = s.selected_player.borrow().clone();
                let idx = cur
                    .and_then(|c| players.iter().position(|p| p.bus_name == c))
                    .unwrap_or(0);
                *s.selected_player.borrow_mut() =
                    Some(players[(idx + 1) % players.len()].bus_name.clone());
                s.update_media(&players);
            }
        });
    });

    // Clock + slider sync while visible (zero polling when hidden)
    let weak = Rc::downgrade(&state);
    let bt_tick = std::cell::Cell::new(0_u8);
    glib::timeout_add_local(Duration::from_millis(500), move || {
        if let Some(s) = weak.upgrade()
            && s.window.is_visible()
        {
            s.refresh_clock();
            s.sync_sliders();
            if s.stack.visible_child_name().as_deref() == Some("bluetooth") {
                let c = bt_tick.get().wrapping_add(1);
                bt_tick.set(c);
                if c.is_multiple_of(4) {
                    let s2 = s.clone();
                    glib::MainContext::default().spawn_local(async move {
                        let bt = services::read_bt_state().await;
                        s2.populate_bt_list(&bt);
                    });
                }
            }
        }
        glib::ControlFlow::Continue
    });

    state.refresh_all();
    state
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--check") {
        println!("Pixel Quick Settings GTK4 and layer-shell target ready");
        return glib::ExitCode::SUCCESS;
    }

    if gtk::init().is_err() || !gtk4_layer_shell::is_supported() {
        eprintln!("Pixel Quick Settings requires a Wayland session with layer-shell support.");
        return glib::ExitCode::FAILURE;
    }

    let app = gtk::Application::new(
        Some("dev.pixel_niri.QuickSettings"),
        gio::ApplicationFlags::HANDLES_COMMAND_LINE,
    );
    let runtime_provider = gtk::CssProvider::new();
    let state_slot: Rc<RefCell<Option<Rc<AppState>>>> = Rc::new(RefCell::new(None));

    let slot = state_slot.clone();
    let provider = runtime_provider.clone();
    app.connect_activate(move |app| {
        if slot.borrow().is_none() {
            let st = build_ui(app, &provider);
            st.window.present();
            *slot.borrow_mut() = Some(st);
        }
    });

    let slot = state_slot.clone();
    app.connect_command_line(move |app, cmd| {
        let args = cmd.arguments();
        let arg = args.get(1).and_then(|s| s.to_str());
        if arg == Some("--quit") {
            app.quit();
            return glib::ExitCode::SUCCESS;
        }
        let already_initialized = slot.borrow().is_some();
        app.activate();
        if let Some(st) = slot.borrow().as_ref() {
            if arg == Some("--toggle") && already_initialized {
                let next = !st.window.is_visible();
                st.window.set_visible(next);
                if next {
                    st.reload_theme_css();
                    st.stack.set_visible_child_name("main");
                    st.refresh_all();
                }
            } else {
                st.reload_theme_css();
                st.stack.set_visible_child_name("main");
                st.window.set_visible(true);
                st.refresh_all();
            }
        }
        glib::ExitCode::SUCCESS
    });

    app.run_with_args(&args)
}
