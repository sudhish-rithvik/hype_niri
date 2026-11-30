mod config;
mod providers;
mod sysinfo;

use gtk::{gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{cell::RefCell, fs, path::PathBuf, rc::Rc, sync::mpsc, time::Duration};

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
    let css = gtk::CssProvider::new();
    let errors = Rc::new(RefCell::new(Vec::new()));
    let found = errors.clone();
    css.connect_parsing_error(move |_, _, error| {
        found.borrow_mut().push(error.to_string());
    });
    css.load_from_string(include_str!("../style.css"));
    if !errors.borrow().is_empty() {
        return Err(errors.borrow().join("\n"));
    }
    gtk::style_context_add_provider_for_display(
        &display,
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 2,
    );
    Ok(())
}

struct DashCard {
    root: gtk::Box,
    value: gtk::Label,
    sub: gtk::Label,
    bar: gtk::ProgressBar,
}

fn make_dash_card(title: &str) -> DashCard {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 4);
    root.add_css_class("dash-card");
    root.set_hexpand(true);
    let t = gtk::Label::new(Some(title));
    t.add_css_class("dash-title");
    t.set_xalign(0.0);
    let value = gtk::Label::new(Some("--"));
    value.add_css_class("dash-value");
    value.set_xalign(0.0);
    let sub = gtk::Label::new(Some("..."));
    sub.add_css_class("dash-sub");
    sub.set_xalign(0.0);
    sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let bar = gtk::ProgressBar::new();
    bar.add_css_class("dash-bar");
    root.append(&t);
    root.append(&value);
    root.append(&sub);
    root.append(&bar);
    DashCard { root, value, sub, bar }
}

fn apply_placement(window: &gtk::ApplicationWindow, placement: &str) {
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        window.set_anchor(edge, false);
    }
    match placement {
        "top-right" => {
            window.set_anchor(Edge::Top, true);
            window.set_anchor(Edge::Right, true);
            window.set_margin(Edge::Top, 64);
            window.set_margin(Edge::Right, 20);
        }
        "bottom-left" => {
            window.set_anchor(Edge::Bottom, true);
            window.set_anchor(Edge::Left, true);
            window.set_margin(Edge::Bottom, 86);
            window.set_margin(Edge::Left, 20);
        }
        "bottom-right" => {
            window.set_anchor(Edge::Bottom, true);
            window.set_anchor(Edge::Right, true);
            window.set_margin(Edge::Bottom, 86);
            window.set_margin(Edge::Right, 20);
        }
        "center" => {}
        _ => {
            window.set_anchor(Edge::Top, true);
            window.set_anchor(Edge::Left, true);
            window.set_margin(Edge::Top, 64);
            window.set_margin(Edge::Left, 20);
        }
    }
}

fn build_ui(app: &gtk::Application, runtime_provider: &gtk::CssProvider) {
    if let Err(err) = load_styles(runtime_provider) {
        eprintln!("pixel-widgets style error: {err}");
    }
    let cfg = config::load_config();
    if !cfg.enabled {
        return;
    }

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Pixel Widgets")
        .build();
    window.set_widget_name("pixel-widgets-window");
    window.init_layer_shell();
    window.set_namespace(Some("pixel-widgets"));
    window.set_layer(Layer::Bottom);
    window.set_exclusive_zone(-1);
    window.set_keyboard_mode(KeyboardMode::None);
    apply_placement(&window, &cfg.placement);

    let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
    root.set_widget_name("pixel-widgets-root");
    match cfg.size.as_str() {
        "compact" => root.add_css_class("widget-compact"),
        "large" => root.add_css_class("widget-large"),
        _ => root.add_css_class("widget-medium"),
    }

    // Part A: At a Glance
    let aag_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    aag_card.add_css_class("widget-card");
    aag_card.set_visible(cfg.at_a_glance.enabled);

    let clock_lbl = gtk::Label::new(Some("12:00"));
    clock_lbl.add_css_class("aag-clock");
    clock_lbl.set_xalign(0.0);
    clock_lbl.set_visible(cfg.at_a_glance.show_clock);

    let date_lbl = gtk::Label::new(Some("Monday, November 30"));
    date_lbl.add_css_class("aag-date");
    date_lbl.set_xalign(0.0);
    date_lbl.set_visible(cfg.at_a_glance.show_date);

    let pills_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let weather_pill = gtk::Label::new(Some("Weather unconfigured"));
    weather_pill.add_css_class("aag-pill");
    weather_pill.add_css_class("muted");
    weather_pill.set_visible(cfg.at_a_glance.show_weather);

    let bat_pill = gtk::Label::new(Some("AC"));
    bat_pill.add_css_class("aag-pill");
    bat_pill.set_visible(cfg.at_a_glance.show_battery);

    let alarm_pill = gtk::Label::new(None);
    alarm_pill.add_css_class("aag-pill");
    alarm_pill.set_visible(false);

    pills_row.append(&weather_pill);
    pills_row.append(&bat_pill);
    pills_row.append(&alarm_pill);

    let cal_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    cal_box.set_visible(cfg.at_a_glance.show_calendar);

    aag_card.append(&clock_lbl);
    aag_card.append(&date_lbl);
    aag_card.append(&pills_row);
    aag_card.append(&cal_box);
    root.append(&aag_card);

    // Part C: System Dashboard
    let dash_grid = gtk::Grid::new();
    dash_grid.set_column_spacing(8);
    dash_grid.set_row_spacing(8);
    dash_grid.set_column_homogeneous(true);
    dash_grid.set_visible(cfg.dashboard.enabled);

    let cpu_card = make_dash_card("CPU");
    let mem_card = make_dash_card("Memory");
    let bat_card = make_dash_card("Battery");
    let net_card = make_dash_card("Network");
    let disk_card = make_dash_card("Storage (/)");

    cpu_card.root.set_visible(cfg.dashboard.show_cpu);
    mem_card.root.set_visible(cfg.dashboard.show_memory);
    bat_card.root.set_visible(cfg.dashboard.show_battery);
    net_card.root.set_visible(cfg.dashboard.show_network);
    disk_card.root.set_visible(cfg.dashboard.show_storage);

    dash_grid.attach(&cpu_card.root, 0, 0, 1, 1);
    dash_grid.attach(&mem_card.root, 1, 0, 1, 1);
    dash_grid.attach(&bat_card.root, 0, 1, 1, 1);
    dash_grid.attach(&net_card.root, 1, 1, 1, 1);
    dash_grid.attach(&disk_card.root, 0, 2, 2, 1);
    root.append(&dash_grid);

    window.set_child(Some(&root));

    let refresh_clock = {
        let clock_lbl = clock_lbl.clone();
        let date_lbl = date_lbl.clone();
        let alarm_pill = alarm_pill.clone();
        let show_alarm = cfg.at_a_glance.show_alarm;
        move || {
            if let Ok(now) = glib::DateTime::now_local() {
                if let Ok(t) = now.format("%H:%M") {
                    clock_lbl.set_text(&t);
                }
                if let Ok(d) = now.format("%A, %B %e") {
                    date_lbl.set_text(d.trim());
                }
            }
            if show_alarm && let Some(alarm) = providers::read_next_alarm() {
                alarm_pill.set_text(&format!("Alarm {alarm}"));
                alarm_pill.set_visible(true);
            } else {
                alarm_pill.set_visible(false);
            }
        }
    };

    let refresh_calendar = {
        let cal_box = cal_box.clone();
        move || {
            while let Some(c) = cal_box.first_child() {
                cal_box.remove(&c);
            }
            let items = providers::read_local_calendar();
            if items.is_empty() {
                let lbl = gtk::Label::new(Some("No upcoming events"));
                lbl.add_css_class("aag-event-row");
                lbl.set_xalign(0.0);
                cal_box.append(&lbl);
            } else {
                for item in items {
                    let prefix = if item.is_reminder { "Reminder" } else { "Event" };
                    let text = if item.time.is_empty() {
                        format!("{prefix}: {}", item.summary)
                    } else {
                        format!("{} · {}", item.time, item.summary)
                    };
                    let lbl = gtk::Label::new(Some(&text));
                    lbl.add_css_class("aag-event-row");
                    lbl.set_xalign(0.0);
                    lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    cal_box.append(&lbl);
                }
            }
        }
    };

    let prev_cpu = Rc::new(RefCell::new(sysinfo::read_cpu_sample()));
    let prev_net = Rc::new(RefCell::new(sysinfo::read_net_sample().1));

    let refresh_sys = {
        let prev_cpu = prev_cpu.clone();
        let prev_net = prev_net.clone();
        let bat_pill = bat_pill.clone();
        move || {
            if let Some(curr) = sysinfo::read_cpu_sample() {
                let pct = prev_cpu
                    .borrow()
                    .as_ref()
                    .and_then(|p| sysinfo::cpu_percent(p, &curr))
                    .unwrap_or(0.0);
                *prev_cpu.borrow_mut() = Some(curr);
                cpu_card.value.set_text(&format!("{pct:.0}%"));
                cpu_card.bar.set_fraction((pct / 100.0).clamp(0.0, 1.0));
                if let Some(temp) = sysinfo::read_cpu_temp() {
                    cpu_card.sub.set_text(&format!("{temp:.0}°C"));
                } else {
                    cpu_card.sub.set_text("Temp unavailable");
                }
            }

            let (mem_used, mem_total, mem_pct) = sysinfo::read_memory();
            mem_card.value.set_text(&format!("{mem_pct:.0}%"));
            mem_card
                .sub
                .set_text(&format!("{mem_used:.1} / {mem_total:.1} GB"));
            mem_card.bar.set_fraction((mem_pct / 100.0).clamp(0.0, 1.0));

            let (bat_pct, bat_status, bat_health) = sysinfo::read_battery();
            if let Some(pct) = bat_pct {
                let st = bat_status.as_deref().unwrap_or("Battery");
                bat_pill.set_text(&format!("{pct}% · {st}"));
                bat_pill.set_visible(cfg.at_a_glance.show_battery);
                bat_card.value.set_text(&format!("{pct}%"));
                bat_card.bar.set_fraction(f64::from(pct) / 100.0);
                let sub = match bat_health {
                    Some(h) => format!("{st} · Health {h}%"),
                    None => st.to_string(),
                };
                bat_card.sub.set_text(&sub);
            } else {
                bat_pill.set_visible(false);
                bat_card.value.set_text("N/A");
                bat_card.sub.set_text("No battery detected");
                bat_card.bar.set_fraction(0.0);
            }

            let (net_up, curr_net) = sysinfo::read_net_sample();
            let rx_kbps = curr_net.rx_bytes.saturating_sub(prev_net.borrow().rx_bytes) as f64 / 3072.0;
            let tx_kbps = curr_net.tx_bytes.saturating_sub(prev_net.borrow().tx_bytes) as f64 / 3072.0;
            *prev_net.borrow_mut() = curr_net;
            net_card.value.set_text(if net_up { "Online" } else { "Offline" });
            net_card
                .sub
                .set_text(&format!("↓ {rx_kbps:.1} KB/s · ↑ {tx_kbps:.1} KB/s"));
            net_card.bar.set_fraction(if net_up { 1.0 } else { 0.0 });

            let (d_used, d_total, d_avail, d_pct) = sysinfo::read_storage_root();
            disk_card.value.set_text(&format!("{d_pct:.0}%"));
            disk_card
                .sub
                .set_text(&format!("{d_used:.0} / {d_total:.0} GB ({d_avail:.0} GB free)"));
            disk_card.bar.set_fraction((d_pct / 100.0).clamp(0.0, 1.0));
        }
    };

    refresh_clock();
    refresh_calendar();
    refresh_sys();

    // Async weather fetch (never blocks UI)
    let (w_tx, w_rx) = mpsc::channel::<providers::WeatherState>();
    let w_cfg = cfg.weather.clone();
    std::thread::spawn(move || {
        let _ = w_tx.send(providers::fetch_weather(&w_cfg));
    });
    glib::timeout_add_local(Duration::from_millis(250), move || {
        if let Ok(state) = w_rx.try_recv() {
            match state {
                providers::WeatherState::Unconfigured => {
                    weather_pill.set_text("Weather unconfigured");
                    weather_pill.add_css_class("muted");
                }
                providers::WeatherState::Unavailable(reason) => {
                    weather_pill.set_text(&reason);
                    weather_pill.add_css_class("muted");
                }
                providers::WeatherState::Ready { condition, temp, location } => {
                    weather_pill.set_text(&format!("{temp} · {condition} ({location})"));
                    weather_pill.remove_css_class("muted");
                }
            }
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });

    glib::timeout_add_local(Duration::from_secs(15), move || {
        refresh_clock();
        glib::ControlFlow::Continue
    });
    glib::timeout_add_local(Duration::from_secs(3), move || {
        refresh_sys();
        glib::ControlFlow::Continue
    });

    window.present();
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--check") {
        println!("Pixel Widgets GTK4 and layer-shell target ready");
        return glib::ExitCode::SUCCESS;
    }

    if gtk::init().is_err() || !gtk4_layer_shell::is_supported() {
        eprintln!("Pixel Widgets requires a Wayland session with layer-shell support.");
        return glib::ExitCode::FAILURE;
    }

    let app = gtk::Application::new(
        Some("dev.pixel_niri.Widgets"),
        gio::ApplicationFlags::FLAGS_NONE,
    );
    let runtime_provider = gtk::CssProvider::new();
    let provider_for_activate = runtime_provider.clone();
    app.connect_activate(move |app| {
        if app.windows().is_empty() {
            build_ui(app, &provider_for_activate);
        }
    });

    let provider_for_sig = runtime_provider.clone();
    let sigusr1 = glib_unix::unix_signal_add_local(10, move || {
        if let Ok(custom) = fs::read_to_string(runtime_tokens_path()) {
            provider_for_sig.load_from_string(&custom);
        }
        glib::ControlFlow::Continue
    });

    let code = app.run_with_args(&args);
    sigusr1.remove();
    code
}
