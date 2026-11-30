mod mako;
mod media;

use gtk::{gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{cell::Cell, cell::RefCell, fs, path::PathBuf, process::Command, rc::Rc, time::Duration};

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

struct ShadeState {
    window: gtk::ApplicationWindow,
    revealer: gtk::Revealer,
    runtime_provider: gtk::CssProvider,
    show_history: Cell<bool>,
    dnd_btn: gtk::Button,
    history_btn: gtk::Button,
    clear_btn: gtk::Button,
    list_box: gtk::Box,
    media_art: gtk::Image,
    media_title: gtk::Label,
    media_sub: gtk::Label,
    media_progress: gtk::ProgressBar,
    media_time: gtk::Label,
    media_play: gtk::Button,
    media_prev: gtk::Button,
    media_next: gtk::Button,
    media_player_btn: gtk::Button,
    selected_player: RefCell<Option<String>>,
}

impl ShadeState {
    fn reload_css(&self) {
        if let Ok(custom) = fs::read_to_string(runtime_tokens_path()) {
            self.runtime_provider.load_from_string(&custom);
        }
    }

    fn refresh_all(self: &Rc<Self>) {
        let dnd = mako::read_dnd().unwrap_or(false);
        if dnd {
            self.dnd_btn.add_css_class("active");
        } else {
            self.dnd_btn.remove_css_class("active");
        }
        self.dnd_btn.set_tooltip_text(Some(if dnd {
            "Do Not Disturb: On"
        } else {
            "Do Not Disturb: Off"
        }));

        if self.show_history.get() {
            self.history_btn.add_css_class("active");
        } else {
            self.history_btn.remove_css_class("active");
        }

        self.refresh_notifications();

        let weak = Rc::downgrade(self);
        glib::MainContext::default().spawn_local(async move {
            let Some(this) = weak.upgrade() else { return };
            let players = media::list_players().await;
            this.update_media(&players);
        });
    }

    fn refresh_notifications(self: &Rc<Self>) {
        while let Some(c) = self.list_box.first_child() {
            self.list_box.remove(&c);
        }

        let items = if self.show_history.get() {
            mako::list_history()
        } else {
            match mako::list_active() {
                Ok(active) => active,
                Err(msg) => {
                    let lbl = gtk::Label::new(Some(&msg));
                    lbl.add_css_class("notif-empty");
                    self.list_box.append(&lbl);
                    self.clear_btn.set_sensitive(false);
                    return;
                }
            }
        };

        if items.is_empty() {
            let text = if self.show_history.get() {
                "No notification history"
            } else {
                "No notifications"
            };
            let lbl = gtk::Label::new(Some(text));
            lbl.add_css_class("notif-empty");
            self.list_box.append(&lbl);
            self.clear_btn.set_sensitive(false);
            return;
        }

        self.clear_btn.set_sensitive(!self.show_history.get());
        let groups = mako::group_by_app(&items);
        for (app_name, group_items) in groups {
            let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            hdr.add_css_class("notif-group-header");
            let icon_name = group_items
                .first()
                .map(|i| i.app_icon.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("notifications-symbolic");
            let app_icon = gtk::Image::from_icon_name(icon_name);
            app_icon.set_pixel_size(16);
            let app_lbl = gtk::Label::new(Some(&app_name));
            app_lbl.set_hexpand(true);
            app_lbl.set_xalign(0.0);
            let badge = gtk::Label::new(Some(&group_items.len().to_string()));
            badge.add_css_class("notif-count-badge");
            hdr.append(&app_icon);
            hdr.append(&app_lbl);
            hdr.append(&badge);
            self.list_box.append(&hdr);

            for item in group_items {
                let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
                card.add_css_class("notif-card");
                if item.urgency == "critical" {
                    card.add_css_class("critical");
                }

                let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                let title = gtk::Label::new(Some(if item.summary.is_empty() {
                    &item.app_name
                } else {
                    &item.summary
                }));
                title.add_css_class("notif-card-title");
                title.set_hexpand(true);
                title.set_xalign(0.0);
                title.set_ellipsize(gtk::pango::EllipsizeMode::End);

                let time = gtk::Label::new(Some(&item.timestamp));
                time.add_css_class("notif-card-time");

                top.append(&title);
                top.append(&time);

                if !self.show_history.get() {
                    let dismiss = gtk::Button::from_icon_name("window-close-symbolic");
                    dismiss.add_css_class("notif-icon-btn");
                    dismiss.set_tooltip_text(Some("Dismiss"));
                    let weak = Rc::downgrade(self);
                    let id = item.id;
                    dismiss.connect_clicked(move |_| {
                        let _ = mako::dismiss(id);
                        if let Some(s) = weak.upgrade() {
                            s.refresh_notifications();
                        }
                    });
                    top.append(&dismiss);
                }
                card.append(&top);

                if !item.body.is_empty() {
                    if item.body.len() > 110 {
                        let exp = gtk::Expander::new(Some(&format!("{}…", &item.body[..80])));
                        let full = gtk::Label::new(Some(&item.body));
                        full.add_css_class("notif-card-body");
                        full.set_wrap(true);
                        full.set_xalign(0.0);
                        exp.set_child(Some(&full));
                        card.append(&exp);
                    } else {
                        let body = gtk::Label::new(Some(&item.body));
                        body.add_css_class("notif-card-body");
                        body.set_wrap(true);
                        body.set_xalign(0.0);
                        card.append(&body);
                    }
                }

                if !item.actions.is_empty() && !self.show_history.get() {
                    let act_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                    for act in &item.actions {
                        let btn = gtk::Button::with_label(&act.label);
                        btn.add_css_class("notif-pill-btn");
                        let id = item.id;
                        let key = act.key.clone();
                        let weak = Rc::downgrade(self);
                        btn.connect_clicked(move |_| {
                            let _ = mako::invoke_action(id, &key);
                            if let Some(s) = weak.upgrade() {
                                s.refresh_notifications();
                            }
                        });
                        act_row.append(&btn);
                    }
                    card.append(&act_row);
                }

                self.list_box.append(&card);
            }
        }
    }

    fn update_media(&self, players: &[media::MediaPlayer]) {
        if players.is_empty() {
            self.media_art.set_icon_name(Some("audio-x-generic-symbolic"));
            self.media_title.set_text("No media playing");
            self.media_sub.set_text("Start VLC, Firefox, or another MPRIS player");
            self.media_progress.set_fraction(0.0);
            self.media_time.set_text("0:00 / 0:00");
            self.media_play.set_icon_name("media-playback-start-symbolic");
            self.media_play.set_sensitive(false);
            self.media_prev.set_sensitive(false);
            self.media_next.set_sensitive(false);
            self.media_player_btn.set_visible(false);
            return;
        }

        let chosen = {
            let sel = self.selected_player.borrow();
            sel.as_ref()
                .and_then(|name| players.iter().find(|p| &p.bus_name == name))
                .unwrap_or(&players[0])
        };
        *self.selected_player.borrow_mut() = Some(chosen.bus_name.clone());

        if let Some(art) = &chosen.art_path {
            self.media_art.set_from_file(Some(art));
        } else {
            self.media_art.set_icon_name(Some("audio-x-generic-symbolic"));
        }
        self.media_title.set_text(&chosen.title);
        let sub = if chosen.album.is_empty() {
            format!("{} · {}", chosen.artist, chosen.status)
        } else {
            format!("{} · {} · {}", chosen.artist, chosen.album, chosen.status)
        };
        self.media_sub.set_text(&sub);

        let frac = if chosen.length_us > 0 {
            (chosen.position_us as f64 / chosen.length_us as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.media_progress.set_fraction(frac);
        self.media_time.set_text(&format!(
            "{} / {}",
            media::format_duration_us(chosen.position_us),
            media::format_duration_us(chosen.length_us)
        ));

        self.media_play.set_sensitive(true);
        self.media_play.set_icon_name(if chosen.status == "Playing" {
            "media-playback-pause-symbolic"
        } else {
            "media-playback-start-symbolic"
        });
        self.media_prev.set_sensitive(chosen.can_prev);
        self.media_next.set_sensitive(chosen.can_next);
        self.media_player_btn.set_visible(players.len() > 1);
        self.media_player_btn.set_label(&chosen.label);
    }
}

fn build_ui(app: &gtk::Application, runtime_provider: &gtk::CssProvider) -> Rc<ShadeState> {
    if let Err(err) = load_styles(runtime_provider) {
        eprintln!("Notification shade style error: {err}");
    }

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Pixel Notification Centre")
        .build();
    window.set_widget_name("pixel-notif-window");
    window.init_layer_shell();
    window.set_namespace(Some("pixel-notifications"));
    window.set_layer(Layer::Overlay);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Bottom, true);
    window.set_anchor(Edge::Left, true);
    window.set_anchor(Edge::Right, true);
    window.set_keyboard_mode(KeyboardMode::OnDemand);

    let backdrop = gtk::Box::new(gtk::Orientation::Vertical, 0);
    backdrop.set_hexpand(true);
    backdrop.set_vexpand(true);

    let shade = gtk::Box::new(gtk::Orientation::Vertical, 12);
    shade.set_widget_name("pixel-notif-shade");
    shade.set_size_request(400, -1);
    shade.set_halign(gtk::Align::End);
    shade.set_valign(gtk::Align::Start);
    shade.set_margin_top(54);
    shade.set_margin_end(10);

    // Header
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let title = gtk::Label::new(Some("Notifications"));
    title.add_css_class("notif-header-title");
    title.set_hexpand(true);
    title.set_xalign(0.0);

    let dnd_btn = gtk::Button::from_icon_name("notifications-disabled-symbolic");
    dnd_btn.add_css_class("notif-icon-btn");
    dnd_btn.update_property(&[gtk::accessible::Property::Label("Do Not Disturb")]);

    let history_btn = gtk::Button::with_label("History");
    history_btn.add_css_class("notif-pill-btn");

    let settings_btn = gtk::Button::from_icon_name("emblem-system-symbolic");
    settings_btn.add_css_class("notif-icon-btn");
    settings_btn.set_tooltip_text(Some("Quick Settings"));
    settings_btn.connect_clicked(|_| {
        let _ = Command::new("pixel-quick-settings").arg("--toggle").spawn();
    });

    let close_btn = gtk::Button::from_icon_name("window-close-symbolic");
    close_btn.add_css_class("notif-icon-btn");
    close_btn.set_tooltip_text(Some("Close (Esc)"));

    header.append(&title);
    header.append(&dnd_btn);
    header.append(&history_btn);
    header.append(&settings_btn);
    header.append(&close_btn);
    shade.append(&header);

    // Integrated Media Card
    let media_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    media_card.add_css_class("notif-media-card");
    let media_top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let media_art = gtk::Image::from_icon_name("audio-x-generic-symbolic");
    media_art.add_css_class("notif-media-art");
    media_art.set_pixel_size(52);
    let media_info = gtk::Box::new(gtk::Orientation::Vertical, 2);
    media_info.set_hexpand(true);
    media_info.set_valign(gtk::Align::Center);
    let media_title = gtk::Label::new(Some("No media playing"));
    media_title.add_css_class("notif-media-title");
    media_title.set_xalign(0.0);
    media_title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let media_sub = gtk::Label::new(Some("Start VLC, Firefox, or another MPRIS player"));
    media_sub.add_css_class("notif-media-sub");
    media_sub.set_xalign(0.0);
    media_sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
    media_info.append(&media_title);
    media_info.append(&media_sub);
    let media_player_btn = gtk::Button::with_label("Player");
    media_player_btn.add_css_class("notif-pill-btn");
    media_player_btn.set_visible(false);
    media_top.append(&media_art);
    media_top.append(&media_info);
    media_top.append(&media_player_btn);

    let media_progress = gtk::ProgressBar::new();
    media_progress.add_css_class("notif-progress");

    let media_bottom = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let media_time = gtk::Label::new(Some("0:00 / 0:00"));
    media_time.add_css_class("notif-card-time");
    media_time.set_hexpand(true);
    media_time.set_xalign(0.0);
    let media_prev = gtk::Button::from_icon_name("media-skip-backward-symbolic");
    media_prev.add_css_class("notif-icon-btn");
    let media_play = gtk::Button::from_icon_name("media-playback-start-symbolic");
    media_play.add_css_class("notif-icon-btn");
    media_play.add_css_class("primary");
    let media_next = gtk::Button::from_icon_name("media-skip-forward-symbolic");
    media_next.add_css_class("notif-icon-btn");
    media_bottom.append(&media_time);
    media_bottom.append(&media_prev);
    media_bottom.append(&media_play);
    media_bottom.append(&media_next);

    media_card.append(&media_top);
    media_card.append(&media_progress);
    media_card.append(&media_bottom);
    shade.append(&media_card);

    // Notification List
    let scroll = gtk::ScrolledWindow::builder()
        .min_content_height(240)
        .max_content_height(380)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    let list_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    scroll.set_child(Some(&list_box));
    shade.append(&scroll);

    // Footer
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    footer.set_halign(gtk::Align::End);
    let clear_btn = gtk::Button::with_label("Clear all");
    clear_btn.add_css_class("notif-pill-btn");
    footer.append(&clear_btn);
    shade.append(&footer);

    let revealer = gtk::Revealer::new();
    revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    revealer.set_transition_duration(220);
    revealer.set_halign(gtk::Align::End);
    revealer.set_valign(gtk::Align::Start);
    revealer.set_child(Some(&shade));
    revealer.set_reveal_child(true);

    backdrop.append(&revealer);
    window.set_child(Some(&backdrop));

    let state = Rc::new(ShadeState {
        window: window.clone(),
        revealer,
        runtime_provider: runtime_provider.clone(),
        show_history: Cell::new(false),
        dnd_btn,
        history_btn,
        clear_btn,
        list_box,
        media_art,
        media_title,
        media_sub,
        media_progress,
        media_time,
        media_play,
        media_prev,
        media_next,
        media_player_btn,
        selected_player: RefCell::new(None),
    });

    // Close on Esc / outside / button
    let weak = Rc::downgrade(&state);
    close_btn.connect_clicked(move |_| {
        if let Some(s) = weak.upgrade() {
            s.window.set_visible(false);
        }
    });
    let outside = gtk::GestureClick::new();
    let shade_ref = shade.clone();
    let backdrop_ref = backdrop.clone();
    let weak = Rc::downgrade(&state);
    outside.connect_pressed(move |_, _, x, y| {
        if let Some(bounds) = shade_ref.compute_bounds(&backdrop_ref)
            && bounds.contains_point(&gtk::graphene::Point::new(x as f32, y as f32))
        {
            return;
        }
        if let Some(s) = weak.upgrade() {
            s.window.set_visible(false);
        }
    });
    backdrop.add_controller(outside);

    let keys = gtk::EventControllerKey::new();
    let weak = Rc::downgrade(&state);
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            if let Some(s) = weak.upgrade() {
                s.window.set_visible(false);
            }
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.add_controller(keys);

    // Actions
    let weak = Rc::downgrade(&state);
    state.dnd_btn.connect_clicked(move |_| {
        if let Some(s) = weak.upgrade() {
            let cur = mako::read_dnd().unwrap_or(false);
            let _ = mako::set_dnd(!cur);
            s.refresh_all();
        }
    });

    let weak = Rc::downgrade(&state);
    state.history_btn.connect_clicked(move |_| {
        if let Some(s) = weak.upgrade() {
            s.show_history.set(!s.show_history.get());
            s.refresh_all();
        }
    });

    let weak = Rc::downgrade(&state);
    state.clear_btn.connect_clicked(move |_| {
        if let Some(s) = weak.upgrade() {
            let _ = mako::dismiss_all();
            s.refresh_notifications();
        }
    });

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
                let _ = media::invoke(&bus, method).await;
                let players = media::list_players().await;
                s.update_media(&players);
            });
        });
    }

    let weak = Rc::downgrade(&state);
    state.media_player_btn.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        glib::MainContext::default().spawn_local(async move {
            let players = media::list_players().await;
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

    // Periodic refresh ONLY while shade is open (zero idle CPU when hidden!)
    let weak = Rc::downgrade(&state);
    glib::timeout_add_local(Duration::from_secs(2), move || {
        if let Some(s) = weak.upgrade()
            && s.window.is_visible()
        {
            let weak_inner = Rc::downgrade(&s);
            glib::MainContext::default().spawn_local(async move {
                if let Some(s) = weak_inner.upgrade() {
                    let players = media::list_players().await;
                    s.update_media(&players);
                }
            });
        }
        glib::ControlFlow::Continue
    });

    state.refresh_all();
    state
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--check") {
        println!("Pixel Notification Centre GTK4 and layer-shell target ready");
        return glib::ExitCode::SUCCESS;
    }

    if gtk::init().is_err() || !gtk4_layer_shell::is_supported() {
        eprintln!("Pixel Notification Centre requires a Wayland session with layer-shell support.");
        return glib::ExitCode::FAILURE;
    }

    let app = gtk::Application::new(
        Some("dev.pixel_niri.Notifications"),
        gio::ApplicationFlags::HANDLES_COMMAND_LINE,
    );
    let runtime_provider = gtk::CssProvider::new();
    let slot: Rc<RefCell<Option<Rc<ShadeState>>>> = Rc::new(RefCell::new(None));

    let s = slot.clone();
    let p = runtime_provider.clone();
    app.connect_activate(move |app| {
        if s.borrow().is_none() {
            let st = build_ui(app, &p);
            st.window.present();
            *s.borrow_mut() = Some(st);
        }
    });

    let s = slot.clone();
    app.connect_command_line(move |app, cmd| {
        let args = cmd.arguments();
        let arg = args.get(1).and_then(|v| v.to_str());
        if arg == Some("--quit") {
            app.quit();
            return glib::ExitCode::SUCCESS;
        }
        let already_initialized = s.borrow().is_some();
        app.activate();
        if let Some(st) = s.borrow().as_ref() {
            if arg == Some("--toggle") && already_initialized {
                let next = !st.window.is_visible();
                if next {
                    st.reload_css();
                    st.refresh_all();
                    st.revealer.set_reveal_child(false);
                    st.window.set_visible(true);
                    let rev = st.revealer.clone();
                    glib::idle_add_local_once(move || rev.set_reveal_child(true));
                } else {
                    st.revealer.set_reveal_child(false);
                    let win = st.window.clone();
                    glib::timeout_add_local_once(Duration::from_millis(220), move || {
                        win.set_visible(false);
                    });
                }
            } else {
                st.reload_css();
                st.refresh_all();
                st.revealer.set_reveal_child(false);
                st.window.set_visible(true);
                let rev = st.revealer.clone();
                glib::idle_add_local_once(move || rev.set_reveal_child(true));
            }
        }
        glib::ExitCode::SUCCESS
    });

    app.run_with_args(&args)
}
