use gtk::{gdk, gio, glib, prelude::*};
use std::{
    cell::RefCell,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
    time::Duration,
};

fn cfg_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        });
    base.join("pixel-niri")
}

fn run_bin(name: &str, args: &[&str]) -> Result<String, String> {
    let home = std::env::var_os("HOME").unwrap_or_default();
    let script = Path::new(&home).join(".config/scripts").join(name);
    let prog = if script.is_file() {
        script
    } else {
        PathBuf::from(name)
    };
    let out = Command::new(prog)
        .args(args)
        .output()
        .map_err(|e| format!("{name}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn load_styles(runtime_provider: &gtk::CssProvider) {
    let Some(display) = gdk::Display::default() else { return };
    let defaults = gtk::CssProvider::new();
    defaults.load_from_string(include_str!("../../../config/gtk/tokens.css"));
    gtk::style_context_add_provider_for_display(
        &display,
        &defaults,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    if let Ok(custom) = fs::read_to_string(cfg_dir().join("tokens.css")) {
        runtime_provider.load_from_string(&custom);
    }
    gtk::style_context_add_provider_for_display(
        &display,
        runtime_provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
    );
    let css = gtk::CssProvider::new();
    css.load_from_string(include_str!("../style.css"));
    gtk::style_context_add_provider_for_display(
        &display,
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 2,
    );
}

fn section_card(title: &str) -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    card.add_css_class("settings-card");
    let lbl = gtk::Label::new(Some(title));
    lbl.add_css_class("title-large");
    lbl.set_xalign(0.0);
    card.append(&lbl);
    card
}

fn kv_row(key: &str, val: &str) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("settings-row");
    let k = gtk::Label::new(Some(key));
    k.add_css_class("body-medium");
    k.set_hexpand(true);
    k.set_xalign(0.0);
    let v = gtk::Label::new(Some(val));
    v.add_css_class("caption");
    v.set_xalign(1.0);
    row.append(&k);
    row.append(&v);
    row
}

fn niri_outputs_summary() -> Vec<(String, String)> {
    let Some(sock) = std::env::var_os("NIRI_SOCKET") else {
        return Vec::new();
    };
    let Ok(mut stream) = UnixStream::connect(sock) else {
        return Vec::new();
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    if stream.write_all(b"\"Outputs\"\n").is_err() {
        return Vec::new();
    }
    let mut line = String::new();
    if BufReader::new(stream).read_line(&mut line).is_err() {
        return Vec::new();
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&line) else {
        return Vec::new();
    };
    let Some(map) = val.pointer("/Ok/Outputs").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    map.iter()
        .map(|(name, info)| {
            let w = info.pointer("/logical/width").and_then(|v| v.as_u64()).unwrap_or(0);
            let h = info.pointer("/logical/height").and_then(|v| v.as_u64()).unwrap_or(0);
            let scale = info.pointer("/logical/scale").and_then(|v| v.as_f64()).unwrap_or(1.0);
            (name.clone(), format!("{w}×{h} @ scale {scale:.2}"))
        })
        .collect()
}

fn build_ui(app: &gtk::Application, runtime_provider: &gtk::CssProvider) {
    load_styles(runtime_provider);

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Pixel Settings")
        .default_width(880)
        .default_height(580)
        .build();
    window.set_widget_name("pixel-settings-window");

    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);

    // Sidebar
    let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 4);
    sidebar.add_css_class("settings-sidebar");
    sidebar.set_size_request(220, -1);

    let brand = gtk::Label::new(Some("Pixel Settings"));
    brand.add_css_class("headline-medium");
    brand.set_xalign(0.0);
    brand.set_margin_start(10);
    brand.set_margin_bottom(10);
    sidebar.append(&brand);

    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_transition_duration(160);

    let status_bar = gtk::Label::new(None);
    status_bar.add_css_class("caption");
    status_bar.set_xalign(0.0);
    status_bar.set_margin_start(16);
    status_bar.set_margin_bottom(10);

    // 1. Appearance
    let page_appearance = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let c_theme = section_card("Theme & Dynamic Colours");
    let mode_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    for (lbl, val) in [("Light", "light"), ("Dark", "dark"), ("Auto", "auto")] {
        let btn = gtk::Button::with_label(lbl);
        btn.add_css_class("pixel-btn-secondary");
        let rp = runtime_provider.clone();
        let sb = status_bar.clone();
        btn.connect_clicked(move |_| match run_bin("hype-control", &["theme", "set-mode", val]) {
            Ok(m) => {
                if let Ok(css) = fs::read_to_string(cfg_dir().join("tokens.css")) {
                    rp.load_from_string(&css);
                }
                sb.set_text(m.trim());
            }
            Err(e) => sb.set_text(&e),
        });
        mode_row.append(&btn);
    }
    let accent_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    for (lbl, val) in [
        ("Wallpaper", "wallpaper"),
        ("Blue", "blue"),
        ("Purple", "purple"),
        ("Green", "green"),
        ("Neutral", "neutral"),
    ] {
        let btn = gtk::Button::with_label(lbl);
        btn.add_css_class("pixel-btn-secondary");
        let rp = runtime_provider.clone();
        let sb = status_bar.clone();
        btn.connect_clicked(move |_| match run_bin("hype-control", &["theme", "set-accent", val]) {
            Ok(m) => {
                if let Ok(css) = fs::read_to_string(cfg_dir().join("tokens.css")) {
                    rp.load_from_string(&css);
                }
                sb.set_text(m.trim());
            }
            Err(e) => sb.set_text(&e),
        });
        accent_row.append(&btn);
    }
    let open_style = gtk::Button::with_label("Open Wallpaper & style");
    open_style.add_css_class("pixel-btn-primary");
    open_style.set_halign(gtk::Align::Start);
    open_style.connect_clicked(|_| {
        let _ = Command::new(
            Path::new(&std::env::var_os("HOME").unwrap_or_default())
                .join(".config/scripts/pixel-style"),
        )
        .spawn();
    });
    c_theme.append(&mode_row);
    c_theme.append(&accent_row);
    c_theme.append(&open_style);
    let c_typo = section_card("Typography");
    c_typo.append(&kv_row("UI Sans-Serif", "Plus Jakarta Sans / Inter / Adwaita Sans"));
    c_typo.append(&kv_row("Monospace", "JetBrains Mono"));
    page_appearance.append(&c_theme);
    page_appearance.append(&c_typo);

    // 2. Desktop
    let page_desktop = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let c_desk = section_card("Top Panel & Bottom Dock");
    c_desk.append(&kv_row("Top Panel", "Waybar (Material You floating pill)"));
    c_desk.append(&kv_row("Bottom Dock", "pixel-dock (Niri IPC + Favourites)"));
    let desk_btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let restart_bar = gtk::Button::with_label("Reload Top Panel");
    restart_bar.add_css_class("pixel-btn-secondary");
    restart_bar.connect_clicked(|_| {
        let _ = run_bin("hype-control", &["start-waybar", "--restart"]);
    });
    let reload_dock = gtk::Button::with_label("Reload Dock Theme");
    reload_dock.add_css_class("pixel-btn-secondary");
    reload_dock.connect_clicked(|_| {
        let _ = Command::new("pkill").args(["-USR1", "pixel-dock"]).status();
    });
    desk_btns.append(&restart_bar);
    desk_btns.append(&reload_dock);
    c_desk.append(&desk_btns);
    page_desktop.append(&c_desk);

    // 3. Quick Settings
    let page_qs = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let c_qs = section_card("Quick Settings & Control Centre");
    c_qs.append(&kv_row("Primary Tiles", "Internet (NetworkManager), Bluetooth (BlueZ)"));
    c_qs.append(&kv_row("Secondary Tiles", "Battery Saver, Do Not Disturb, Dark Mode, Night Light"));
    let open_qs = gtk::Button::with_label("Open Quick Settings");
    open_qs.add_css_class("pixel-btn-primary");
    open_qs.set_halign(gtk::Align::Start);
    open_qs.connect_clicked(|_| {
        let _ = Command::new(
            Path::new(&std::env::var_os("HOME").unwrap_or_default())
                .join(".config/scripts/pixel-quick-settings"),
        )
        .arg("--toggle")
        .spawn();
    });
    c_qs.append(&open_qs);
    page_qs.append(&c_qs);

    // 4. Notifications
    let page_notif = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let c_notif = section_card("Notifications & Do Not Disturb");
    let dnd_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let dnd_lbl = gtk::Label::new(Some("Do Not Disturb (Mako)"));
    dnd_lbl.set_hexpand(true);
    dnd_lbl.set_xalign(0.0);
    let dnd_switch = gtk::Switch::new();
    let cur_dnd = Command::new("makoctl")
        .arg("mode")
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("do-not-disturb"));
    dnd_switch.set_active(cur_dnd);
    dnd_switch.connect_state_set(|_, active| {
        let flag = if active { "-a" } else { "-r" };
        let _ = Command::new("makoctl")
            .args(["mode", flag, "do-not-disturb"])
            .status();
        glib::Propagation::Proceed
    });
    dnd_row.append(&dnd_lbl);
    dnd_row.append(&dnd_switch);
    let open_shade = gtk::Button::with_label("Open Notification Centre");
    open_shade.add_css_class("pixel-btn-primary");
    open_shade.set_halign(gtk::Align::Start);
    open_shade.connect_clicked(|_| {
        let _ = Command::new(
            Path::new(&std::env::var_os("HOME").unwrap_or_default())
                .join(".config/scripts/pixel-notifications"),
        )
        .arg("--toggle")
        .spawn();
    });
    c_notif.append(&dnd_row);
    c_notif.append(&open_shade);
    page_notif.append(&c_notif);

    // 5. Widgets
    let page_widgets = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let c_wid = section_card("At a Glance & System Dashboard");
    let w_cfg_path = cfg_dir().join("widgets.json");
    let w_json: Rc<RefCell<serde_json::Value>> = Rc::new(RefCell::new(
        fs::read(&w_cfg_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| {
                serde_json::json!({
                    "enabled": true,
                    "size": "medium",
                    "placement": "top-left",
                    "weather": { "provider": "none", "location": null }
                })
            }),
    ));
    let w_loc = gtk::Entry::new();
    w_loc.add_css_class("pixel-input");
    w_loc.set_placeholder_text(Some("Weather city (e.g. Bengaluru) — leave empty for none"));
    if let Some(loc) = w_json.borrow().pointer("/weather/location").and_then(|v| v.as_str()) {
        w_loc.set_text(loc);
    }
    let w_save = gtk::Button::with_label("Save Widget Settings");
    w_save.add_css_class("pixel-btn-primary");
    w_save.set_halign(gtk::Align::Start);
    let sb = status_bar.clone();
    let w_loc_c = w_loc.clone();
    let w_json_c = w_json.clone();
    w_save.connect_clicked(move |_| {
        let loc = w_loc_c.text().trim().to_string();
        let mut wj = w_json_c.borrow_mut();
        if loc.is_empty() {
            wj["weather"]["provider"] = serde_json::json!("none");
            wj["weather"]["location"] = serde_json::Value::Null;
        } else {
            wj["weather"]["provider"] = serde_json::json!("wttr");
            wj["weather"]["location"] = serde_json::json!(loc);
        }
        let _ = fs::create_dir_all(cfg_dir());
        match serde_json::to_vec_pretty(&*wj)
            .map_err(|e| e.to_string())
            .and_then(|b| fs::write(&w_cfg_path, b).map_err(|e| e.to_string()))
        {
            Ok(()) => sb.set_text("Saved widget configuration"),
            Err(e) => sb.set_text(&e),
        }
    });
    c_wid.append(&w_loc);
    c_wid.append(&w_save);
    page_widgets.append(&c_wid);

    // 6. Keyboard & Shortcuts
    let page_keys = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let c_keys = section_card("Pixel Niri Shortcuts");
    for (k, d) in [
        ("Super + A", "Pixel Application Launcher"),
        ("Super + Shift + Q", "Quick Settings & Control Centre"),
        ("Super + Shift + N", "Notification Centre & Media Shade"),
        ("Super + Shift + W", "Wallpaper & style"),
        ("Super + I", "Pixel Settings"),
        ("Super + 1..0", "Switch Niri Workspace 1..10"),
        ("Super + L", "Lock Screen"),
    ] {
        c_keys.append(&kv_row(k, d));
    }
    page_keys.append(&c_keys);

    // 7. Displays
    let page_displays = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let c_disp = section_card("Connected Displays (Niri IPC)");
    let outputs = niri_outputs_summary();
    if outputs.is_empty() {
        c_disp.append(&kv_row("Niri IPC", "No active Niri session detected"));
    } else {
        for (name, desc) in outputs {
            c_disp.append(&kv_row(&name, &desc));
        }
    }
    let refresh_btn = gtk::Button::with_label("Configure Display Refresh Rate");
    refresh_btn.add_css_class("pixel-btn-secondary");
    refresh_btn.set_halign(gtk::Align::Start);
    refresh_btn.connect_clicked(|_| {
        let _ = run_bin("hype-control", &["monitor-refresh"]);
    });
    c_disp.append(&refresh_btn);
    page_displays.append(&c_disp);

    // 8. About & Diagnostics
    let page_about = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let c_about = section_card("Project Pixel Niri");
    c_about.append(&kv_row("Version", "0.1.0 (Material You / Niri)"));
    c_about.append(&kv_row("Toolkit", "Rust + GTK4 + gtk4-layer-shell"));
    c_about.append(&kv_row("Compositor", "Niri (Wayland)"));
    let diag_lbl = gtk::Label::new(Some("Diagnostics not run yet"));
    diag_lbl.add_css_class("caption");
    diag_lbl.set_xalign(0.0);
    diag_lbl.set_wrap(true);
    let diag_btn = gtk::Button::with_label("Run Component Diagnostics");
    diag_btn.add_css_class("pixel-btn-secondary");
    diag_btn.set_halign(gtk::Align::Start);
    let dl = diag_lbl.clone();
    diag_btn.connect_clicked(move |_| {
        let mut lines = Vec::new();
        for bin in [
            "hype-control",
            "pixel-dock",
            "pixel-quick-settings",
            "pixel-widgets",
            "pixel-notifications",
            "pixel-style",
        ] {
            let status = if run_bin(bin, &["--check"]).is_ok() {
                "OK"
            } else {
                "Not in PATH"
            };
            lines.push(format!("{bin}: {status}"));
        }
        dl.set_text(&lines.join("\n"));
    });
    c_about.append(&diag_btn);
    c_about.append(&diag_lbl);
    page_about.append(&c_about);

    let pages: [(&str, &str, gtk::Box); 8] = [
        ("appearance", "Appearance", page_appearance),
        ("desktop", "Desktop", page_desktop),
        ("quick-settings", "Quick Settings", page_qs),
        ("notifications", "Notifications", page_notif),
        ("widgets", "Widgets", page_widgets),
        ("keyboard", "Keyboard", page_keys),
        ("displays", "Displays", page_displays),
        ("about", "About", page_about),
    ];

    let mut nav_btns = Vec::new();
    for (id, label, widget) in pages {
        let scroll = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .hexpand(true)
            .child(&widget)
            .build();
        widget.set_margin_top(16);
        widget.set_margin_bottom(16);
        widget.set_margin_start(18);
        widget.set_margin_end(18);
        stack.add_named(&scroll, Some(id));

        let btn = gtk::Button::with_label(label);
        btn.add_css_class("settings-nav-btn");
        if let Some(child) = btn.child().and_then(|w| w.downcast::<gtk::Label>().ok()) {
            child.set_xalign(0.0);
        }
        if id == "appearance" {
            btn.add_css_class("active");
        }
        sidebar.append(&btn);
        nav_btns.push((id, btn));
    }

    let nav_btns = Rc::new(nav_btns);
    for (id, btn) in nav_btns.iter() {
        let stack = stack.clone();
        let nav_btns = nav_btns.clone();
        let target = *id;
        btn.connect_clicked(move |_| {
            stack.set_visible_child_name(target);
            for (tid, b) in nav_btns.iter() {
                if *tid == target {
                    b.add_css_class("active");
                } else {
                    b.remove_css_class("active");
                }
            }
        });
    }

    let content_col = gtk::Box::new(gtk::Orientation::Vertical, 4);
    content_col.set_hexpand(true);
    content_col.append(&stack);
    content_col.append(&status_bar);

    root.append(&sidebar);
    root.append(&content_col);
    window.set_child(Some(&root));
    window.present();
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--check") {
        println!("Pixel Settings GTK4 target ready");
        return glib::ExitCode::SUCCESS;
    }

    let app = gtk::Application::new(
        Some("dev.pixel_niri.Settings"),
        gio::ApplicationFlags::FLAGS_NONE,
    );
    let runtime_provider = gtk::CssProvider::new();
    let rp = runtime_provider.clone();
    app.connect_activate(move |app| {
        if app.windows().is_empty() {
            build_ui(app, &rp);
        }
    });
    app.run_with_args(&args)
}
