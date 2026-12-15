mod mako;
mod media;

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

const APP_ID: &str = "dev.pixel_niri.DynamicIsland";

const ISLAND_CSS: &str = r#"
window.island-window {
    background-color: transparent;
}
.island-card {
    background-color: #000000;
    border: 1.5px solid rgba(255, 255, 255, 0.14);
    border-radius: 32px;
    padding: 16px 18px;
    box-shadow: 0 18px 44px rgba(0, 0, 0, 0.72);
}
.island-time {
    font-size: 15pt;
    font-weight: 700;
    color: #ffffff;
}
.island-date {
    font-size: 9pt;
    color: rgba(255, 255, 255, 0.55);
}
.island-pill {
    background-color: rgba(255, 255, 255, 0.09);
    border: 1px solid rgba(255, 255, 255, 0.10);
    border-radius: 999px;
    padding: 4px 10px;
    color: #ffffff;
    font-size: 9pt;
    font-weight: 600;
}
.island-pill.low-bat {
    background-color: rgba(255, 69, 58, 0.20);
    border-color: rgba(255, 69, 58, 0.55);
    color: #ff453a;
}
.island-dnd-btn {
    background-color: rgba(255, 255, 255, 0.09);
    border: 1px solid rgba(255, 255, 255, 0.10);
    border-radius: 999px;
    min-width: 34px;
    min-height: 30px;
    padding: 0 10px;
    color: #ffffff;
}
.island-dnd-btn.active {
    background-color: rgba(191, 90, 242, 0.24);
    border-color: rgba(191, 90, 242, 0.60);
    color: #bf5af2;
}
.island-media-box {
    background-color: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 22px;
    padding: 12px 14px;
}
.island-media-art {
    border-radius: 16px;
    background-color: rgba(255, 255, 255, 0.08);
}
.island-now-playing {
    font-size: 8pt;
    font-weight: 700;
    letter-spacing: 0.8px;
    color: #ff7a33;
}
.island-media-title {
    font-size: 11.5pt;
    font-weight: 700;
    color: #ffffff;
}
.island-media-sub {
    font-size: 9pt;
    color: rgba(255, 255, 255, 0.60);
}
.island-ctrl-btn {
    background-color: transparent;
    border-radius: 999px;
    min-width: 36px;
    min-height: 36px;
    color: rgba(255, 255, 255, 0.85);
}
.island-ctrl-btn:hover {
    background-color: rgba(255, 255, 255, 0.10);
}
.island-ctrl-btn.primary {
    background: linear-gradient(135deg, #ff7a33, #ff4f1f);
    color: #ffffff;
    min-width: 44px;
    min-height: 44px;
    box-shadow: 0 4px 16px rgba(255, 94, 36, 0.45);
}
progressbar.island-progress trough {
    min-height: 5px;
    border-radius: 999px;
    background-color: rgba(255, 255, 255, 0.14);
}
progressbar.island-progress progress {
    min-height: 5px;
    border-radius: 999px;
    background: linear-gradient(90deg, #ff7a33, #ff4f1f);
}
.island-dot {
    min-width: 6px;
    min-height: 6px;
    padding: 0;
    border-radius: 999px;
    background-color: rgba(255, 255, 255, 0.22);
    border: none;
}
.island-dot.active {
    min-width: 18px;
    background-color: #ffffff;
}
.island-timer-big {
    font-size: 24pt;
    font-weight: 700;
    color: #ffffff;
}
.island-mode-btn {
    background-color: rgba(255, 255, 255, 0.08);
    border-radius: 999px;
    padding: 3px 12px;
    font-size: 8.5pt;
    font-weight: 600;
    color: rgba(255, 255, 255, 0.70);
}
.island-mode-btn.active {
    background-color: #ffffff;
    color: #000000;
}
"#;

struct IslandState {
    window: gtk::ApplicationWindow,
    time_label: gtk::Label,
    date_label: gtk::Label,
    bat_label: gtk::Label,
    dnd_btn: gtk::Button,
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

fn read_battery() -> Option<(u8, String)> {
    let entries = fs::read_dir("/sys/class/power_supply").ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("BAT") {
            continue;
        }
        let path = entry.path();
        let cap = fs::read_to_string(path.join("capacity"))
            .ok()?
            .trim()
            .parse::<u8>()
            .ok()?;
        let status = fs::read_to_string(path.join("status"))
            .unwrap_or_default()
            .trim()
            .to_string();
        return Some((cap, status));
    }
    None
}

impl IslandState {
    fn refresh_status(&self) {
        let now = glib::DateTime::now_local().ok();
        if let Some(dt) = now {
            if let Ok(t) = dt.format("%H:%M") {
                self.time_label.set_text(&t);
            }
            if let Ok(d) = dt.format("%a, %b %d") {
                self.date_label.set_text(&d);
            }
        }

        if let Some((cap, status)) = read_battery() {
            let icon = if status == "Charging" { "⚡" } else { "🔋" };
            self.bat_label.set_text(&format!("{icon} {cap}%"));
            if cap <= 20 && status == "Discharging" {
                self.bat_label.add_css_class("low-bat");
            } else {
                self.bat_label.remove_css_class("low-bat");
            }
            self.bat_label.set_visible(true);
        } else {
            self.bat_label.set_visible(false);
        }
    }

    fn update_media(&self, players: &[media::MediaPlayer]) {
        if players.is_empty() {
            self.media_art.set_icon_name(Some("audio-x-generic-symbolic"));
            self.media_title.set_text("No media playing");
            self.media_sub.set_text("Start VLC or Spotify to control playback");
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
            if Path::new(art).exists() {
                self.media_art.set_from_file(Some(art));
            } else {
                self.media_art.set_icon_name(Some("audio-x-generic-symbolic"));
            }
        } else {
            self.media_art.set_icon_name(Some("audio-x-generic-symbolic"));
        }

        self.media_title.set_text(&chosen.title);
        self.media_sub
            .set_text(&format!("{} · {}", chosen.artist, chosen.status));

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

fn build_ui(app: &gtk::Application) -> Rc<IslandState> {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(ISLAND_CSS);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER,
        );
    }

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Dynamic Island")
        .default_width(380)
        .resizable(false)
        .build();
    window.add_css_class("island-window");

    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_namespace(Some("pixel-dynamic-island"));
    window.set_keyboard_mode(KeyboardMode::OnDemand);
    window.set_anchor(Edge::Top, true);
    window.set_margin(Edge::Top, 8);

    let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    card.add_css_class("island-card");
    card.set_width_request(360);

    // Top row: Time/Date + Battery + DND
    let top_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let time_box = gtk::Box::new(gtk::Orientation::Vertical, 1);
    let time_label = gtk::Label::new(Some("--:--"));
    time_label.add_css_class("island-time");
    time_label.set_halign(gtk::Align::Start);
    let date_label = gtk::Label::new(Some(""));
    date_label.add_css_class("island-date");
    date_label.set_halign(gtk::Align::Start);
    time_box.append(&time_label);
    time_box.append(&date_label);
    time_box.set_hexpand(true);
    top_row.append(&time_box);

    let bat_label = gtk::Label::new(Some(""));
    bat_label.add_css_class("island-pill");
    top_row.append(&bat_label);

    let dnd_btn = gtk::Button::from_icon_name("weather-clear-night-symbolic");
    dnd_btn.add_css_class("island-dnd-btn");
    dnd_btn.set_tooltip_text(Some("Toggle Do Not Disturb"));
    top_row.append(&dnd_btn);

    card.append(&top_row);

    // Media Player Card
    let media_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    media_box.add_css_class("island-media-box");

    let media_top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let media_art = gtk::Image::from_icon_name("audio-x-generic-symbolic");
    media_art.set_pixel_size(64);
    media_art.add_css_class("island-media-art");
    media_top.append(&media_art);

    let media_info = gtk::Box::new(gtk::Orientation::Vertical, 3);
    media_info.set_hexpand(true);
    media_info.set_valign(gtk::Align::Center);
    let now_playing = gtk::Label::new(Some("ılılı NOW PLAYING"));
    now_playing.add_css_class("island-now-playing");
    now_playing.set_halign(gtk::Align::Start);
    let media_title = gtk::Label::new(Some("No media playing"));
    media_title.add_css_class("island-media-title");
    media_title.set_halign(gtk::Align::Start);
    media_title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    media_title.set_max_width_chars(22);
    let media_sub = gtk::Label::new(Some("Start VLC or Spotify to control playback"));
    media_sub.add_css_class("island-media-sub");
    media_sub.set_halign(gtk::Align::Start);
    media_sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
    media_sub.set_max_width_chars(24);
    media_info.append(&now_playing);
    media_info.append(&media_title);
    media_info.append(&media_sub);
    media_top.append(&media_info);

    let media_player_btn = gtk::Button::with_label("Player");
    media_player_btn.add_css_class("island-pill");
    media_player_btn.set_visible(false);
    media_top.append(&media_player_btn);
    media_box.append(&media_top);

    let media_progress = gtk::ProgressBar::new();
    media_progress.add_css_class("island-progress");
    media_box.append(&media_progress);

    let media_bottom = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let media_time = gtk::Label::new(Some("0:00 / 0:00"));
    media_time.add_css_class("island-media-sub");
    media_time.set_hexpand(true);
    media_time.set_halign(gtk::Align::Start);
    media_bottom.append(&media_time);

    let media_prev = gtk::Button::from_icon_name("media-skip-backward-symbolic");
    media_prev.add_css_class("island-ctrl-btn");
    let media_play = gtk::Button::from_icon_name("media-playback-start-symbolic");
    media_play.add_css_class("island-ctrl-btn");
    media_play.add_css_class("primary");
    let media_next = gtk::Button::from_icon_name("media-skip-forward-symbolic");
    media_next.add_css_class("island-ctrl-btn");
    media_bottom.append(&media_prev);
    media_bottom.append(&media_play);
    media_bottom.append(&media_next);
    media_box.append(&media_bottom);

    // Stack for 4 swipeable pages: media | timer | record | voice
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::SlideLeftRight);
    stack.set_transition_duration(220);
    stack.add_named(&media_box, Some("media"));

    // Page 2: Timer / Stopwatch
    let timer_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    timer_box.add_css_class("island-media-box");
    let mode_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    mode_row.set_halign(gtk::Align::Center);
    let pomo_btn = gtk::Button::with_label("Pomodoro");
    pomo_btn.add_css_class("island-mode-btn");
    pomo_btn.add_css_class("active");
    let sw_btn = gtk::Button::with_label("Stopwatch");
    sw_btn.add_css_class("island-mode-btn");
    mode_row.append(&pomo_btn);
    mode_row.append(&sw_btn);
    timer_box.append(&mode_row);

    let timer_display = gtk::Label::new(Some("25:00"));
    timer_display.add_css_class("island-timer-big");
    timer_box.append(&timer_display);

    let timer_ctrls = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    timer_ctrls.set_halign(gtk::Align::Center);
    let timer_toggle = gtk::Button::from_icon_name("media-playback-start-symbolic");
    timer_toggle.add_css_class("island-ctrl-btn");
    timer_toggle.add_css_class("primary");
    let timer_reset = gtk::Button::from_icon_name("view-refresh-symbolic");
    timer_reset.add_css_class("island-ctrl-btn");
    timer_ctrls.append(&timer_toggle);
    timer_ctrls.append(&timer_reset);
    timer_box.append(&timer_ctrls);
    stack.add_named(&timer_box, Some("timer"));

    // Page 3: Screen Record
    let rec_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
    rec_box.add_css_class("island-media-box");
    let rec_title = gtk::Label::new(Some("Screen Record"));
    rec_title.add_css_class("island-media-title");
    let rec_sub = gtk::Label::new(Some("Record display with wf-recorder / wl-screenrec"));
    rec_sub.add_css_class("island-media-sub");
    rec_sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let rec_btn = gtk::Button::with_label("Start Recording");
    rec_btn.add_css_class("island-mode-btn");
    rec_btn.add_css_class("active");
    rec_btn.set_halign(gtk::Align::Center);
    rec_box.append(&rec_title);
    rec_box.append(&rec_sub);
    rec_box.append(&rec_btn);
    stack.add_named(&rec_box, Some("record"));

    // Page 4: Voice to Text (Hype Flow)
    let voice_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
    voice_box.add_css_class("island-media-box");
    let voice_title = gtk::Label::new(Some("Voice to Text"));
    voice_title.add_css_class("island-media-title");
    let voice_sub = gtk::Label::new(Some("Open Hype Flow to start dictation"));
    voice_sub.add_css_class("island-media-sub");
    let voice_btn = gtk::Button::with_label("Start Dictation");
    voice_btn.add_css_class("island-mode-btn");
    voice_btn.add_css_class("active");
    voice_btn.set_halign(gtk::Align::Center);
    voice_box.append(&voice_title);
    voice_box.append(&voice_sub);
    voice_box.append(&voice_btn);
    stack.add_named(&voice_box, Some("voice"));

    card.append(&stack);

    // Page indicator dots
    let dots_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    dots_row.set_halign(gtk::Align::Center);
    let page_names = ["media", "timer", "record", "voice"];
    let mut dots = Vec::new();
    for (i, _) in page_names.iter().enumerate() {
        let dot = gtk::Button::new();
        dot.add_css_class("island-dot");
        if i == 0 {
            dot.add_css_class("active");
        }
        dots_row.append(&dot);
        dots.push(dot);
    }
    card.append(&dots_row);

    let page_idx = Rc::new(Cell::new(0usize));
    let dots_rc = Rc::new(dots);
    let switch_page: Rc<dyn Fn(usize)> = {
        let stack = stack.clone();
        let page_idx = page_idx.clone();
        let dots_rc = dots_rc.clone();
        Rc::new(move |idx: usize| {
            let idx = idx % page_names.len();
            page_idx.set(idx);
            stack.set_visible_child_name(page_names[idx]);
            for (i, d) in dots_rc.iter().enumerate() {
                if i == idx {
                    d.add_css_class("active");
                } else {
                    d.remove_css_class("active");
                }
            }
        })
    };

    for (i, d) in dots_rc.iter().enumerate() {
        let sw = switch_page.clone();
        d.connect_clicked(move |_| sw(i));
    }

    // Two-finger horizontal swipe via touchpad scroll
    let scroll_ctrl = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::HORIZONTAL);
    let last_swipe = Rc::new(RefCell::new(Instant::now() - Duration::from_secs(1)));
    let sw_scroll = switch_page.clone();
    let page_idx_scroll = page_idx.clone();
    scroll_ctrl.connect_scroll(move |_, dx, _| {
        let mut last = last_swipe.borrow_mut();
        if last.elapsed() < Duration::from_millis(280) || dx.abs() < 0.35 {
            return glib::Propagation::Proceed;
        }
        *last = Instant::now();
        let cur = page_idx_scroll.get();
        let next = if dx > 0.0 {
            (cur + 1) % 4
        } else {
            (cur + 3) % 4
        };
        sw_scroll(next);
        glib::Propagation::Stop
    });
    card.add_controller(scroll_ctrl);

    // Timer / Stopwatch logic
    let is_pomo = Rc::new(Cell::new(true));
    let running = Rc::new(Cell::new(false));
    let secs = Rc::new(Cell::new(25 * 60i64));
    let format_secs = |s: i64| format!("{:02}:{:02}", s / 60, s % 60);

    {
        let is_pomo = is_pomo.clone();
        let running = running.clone();
        let secs = secs.clone();
        let disp = timer_display.clone();
        let tgl = timer_toggle.clone();
        let p_btn = pomo_btn.clone();
        let s_btn = sw_btn.clone();
        pomo_btn.connect_clicked(move |_| {
            is_pomo.set(true);
            running.set(false);
            secs.set(25 * 60);
            disp.set_text("25:00");
            tgl.set_icon_name("media-playback-start-symbolic");
            p_btn.add_css_class("active");
            s_btn.remove_css_class("active");
        });
    }
    {
        let is_pomo = is_pomo.clone();
        let running = running.clone();
        let secs = secs.clone();
        let disp = timer_display.clone();
        let tgl = timer_toggle.clone();
        let p_btn = pomo_btn.clone();
        let s_btn = sw_btn.clone();
        sw_btn.connect_clicked(move |_| {
            is_pomo.set(false);
            running.set(false);
            secs.set(0);
            disp.set_text("00:00");
            tgl.set_icon_name("media-playback-start-symbolic");
            s_btn.add_css_class("active");
            p_btn.remove_css_class("active");
        });
    }
    {
        let running = running.clone();
        let tgl = timer_toggle.clone();
        timer_toggle.connect_clicked(move |_| {
            let next = !running.get();
            running.set(next);
            tgl.set_icon_name(if next {
                "media-playback-pause-symbolic"
            } else {
                "media-playback-start-symbolic"
            });
        });
    }
    {
        let is_pomo = is_pomo.clone();
        let running = running.clone();
        let secs = secs.clone();
        let disp = timer_display.clone();
        let tgl = timer_toggle.clone();
        timer_reset.connect_clicked(move |_| {
            running.set(false);
            let init = if is_pomo.get() { 25 * 60 } else { 0 };
            secs.set(init);
            disp.set_text(&format_secs(init));
            tgl.set_icon_name("media-playback-start-symbolic");
        });
    }
    {
        let is_pomo = is_pomo.clone();
        let running = running.clone();
        let secs = secs.clone();
        let disp = timer_display.clone();
        let tgl = timer_toggle.clone();
        glib::timeout_add_local(Duration::from_secs(1), move || {
            if running.get() {
                let cur = secs.get();
                if is_pomo.get() {
                    if cur > 0 {
                        secs.set(cur - 1);
                        disp.set_text(&format_secs(cur - 1));
                    } else {
                        running.set(false);
                        tgl.set_icon_name("media-playback-start-symbolic");
                    }
                } else {
                    secs.set(cur + 1);
                    disp.set_text(&format_secs(cur + 1));
                }
            }
            glib::ControlFlow::Continue
        });
    }

    // Screen record logic
    {
        let rec_btn_c = rec_btn.clone();
        let rec_sub_c = rec_sub.clone();
        rec_btn.connect_clicked(move |_| {
            let is_rec = Command::new("pgrep")
                .args(["-x", "wf-recorder"])
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
                || Command::new("pgrep")
                    .args(["-x", "wl-screenrec"])
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
            if is_rec {
                let _ = Command::new("pkill").args(["-INT", "-x", "wf-recorder"]).status();
                let _ = Command::new("pkill").args(["-INT", "-x", "wl-screenrec"]).status();
                rec_btn_c.set_label("Start Recording");
                rec_sub_c.set_text("Recording saved to ~/Videos");
                return;
            }
            let videos = glib::home_dir().join("Videos");
            let _ = fs::create_dir_all(&videos);
            let ts = glib::DateTime::now_local()
                .ok()
                .and_then(|d| d.format("%Y%m%d-%H%M%S").ok())
                .unwrap_or_else(|| "rec".into());
            let out = videos.join(format!("recording-{ts}.mp4"));
            if Command::new("wf-recorder").arg("-f").arg(&out).spawn().is_ok()
                || Command::new("wl-screenrec").arg("-f").arg(&out).spawn().is_ok()
            {
                rec_btn_c.set_label("Stop Recording");
                rec_sub_c.set_text(&format!("Recording: {}", out.display()));
            } else {
                rec_sub_c.set_text("Install wf-recorder or wl-screenrec");
            }
        });
    }

    // Voice to Text (Hype Flow) logic
    {
        let voice_sub_c = voice_sub.clone();
        voice_btn.connect_clicked(move |_| {
            let script = glib::home_dir().join(".config/scripts/hype-flow");
            if script.exists() && Command::new(&script).spawn().is_ok() {
                voice_sub_c.set_text("Hype Flow launched");
            } else if Command::new("hype-flow").spawn().is_ok() {
                voice_sub_c.set_text("Hype Flow launched");
            } else {
                voice_sub_c.set_text("Hype Flow not installed");
            }
        });
    }

    window.set_child(Some(&card));

    let state = Rc::new(IslandState {
        window: window.clone(),
        time_label,
        date_label,
        bat_label,
        dnd_btn: dnd_btn.clone(),
        media_art,
        media_title,
        media_sub,
        media_progress,
        media_time,
        media_play: media_play.clone(),
        media_prev: media_prev.clone(),
        media_next: media_next.clone(),
        media_player_btn: media_player_btn.clone(),
        selected_player: RefCell::new(None),
    });

    // Escape to close
    let key_ctrl = gtk::EventControllerKey::new();
    let weak = Rc::downgrade(&state);
    key_ctrl.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            if let Some(s) = weak.upgrade() {
                s.window.set_visible(false);
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    window.add_controller(key_ctrl);

    // DND toggle
    let weak = Rc::downgrade(&state);
    dnd_btn.connect_clicked(move |_| {
        let currently = mako::read_dnd().unwrap_or(false);
        let _ = mako::set_dnd(!currently);
        if let Some(s) = weak.upgrade() {
            if !currently {
                s.dnd_btn.add_css_class("active");
            } else {
                s.dnd_btn.remove_css_class("active");
            }
        }
    });

    // Media controls
    for (btn, method) in [
        (media_play, "PlayPause"),
        (media_prev, "Previous"),
        (media_next, "Next"),
    ] {
        let weak = Rc::downgrade(&state);
        btn.connect_clicked(move |_| {
            let Some(s) = weak.upgrade() else { return };
            let Some(bus) = s.selected_player.borrow().clone() else {
                return;
            };
            let weak_inner = Rc::downgrade(&s);
            glib::MainContext::default().spawn_local(async move {
                let _ = media::invoke(&bus, method).await;
                let players = media::list_players().await;
                if let Some(st) = weak_inner.upgrade() {
                    st.update_media(&players);
                }
            });
        });
    }

    // Cycle players
    let weak = Rc::downgrade(&state);
    media_player_btn.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        let weak_inner = Rc::downgrade(&s);
        glib::MainContext::default().spawn_local(async move {
            let players = media::list_players().await;
            if players.len() <= 1 {
                return;
            }
            if let Some(st) = weak_inner.upgrade() {
                let cur = st.selected_player.borrow().clone();
                let idx = cur
                    .and_then(|c| players.iter().position(|p| p.bus_name == c))
                    .map(|i| (i + 1) % players.len())
                    .unwrap_or(0);
                *st.selected_player.borrow_mut() = Some(players[idx].bus_name.clone());
                st.update_media(&players);
            }
        });
    });

    // Initial refresh + 2s timer while visible
    let weak = Rc::downgrade(&state);
    let do_refresh = move || {
        let Some(s) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if s.window.is_visible() {
            s.refresh_status();
            let dnd = mako::read_dnd().unwrap_or(false);
            if dnd {
                s.dnd_btn.add_css_class("active");
            } else {
                s.dnd_btn.remove_css_class("active");
            }
            let weak_inner = Rc::downgrade(&s);
            glib::MainContext::default().spawn_local(async move {
                let players = media::list_players().await;
                if let Some(st) = weak_inner.upgrade() {
                    st.update_media(&players);
                }
            });
        }
        glib::ControlFlow::Continue
    };
    do_refresh();
    glib::timeout_add_local(Duration::from_secs(2), do_refresh);

    state
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--check") {
        println!("Pixel Dynamic Island GTK4 and layer-shell target ready");
        return glib::ExitCode::SUCCESS;
    }

    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    let state: Rc<RefCell<Option<Rc<IslandState>>>> = Rc::new(RefCell::new(None));
    let state_cl = state.clone();

    app.connect_command_line(move |app, cmd| {
        let args = cmd.arguments();
        let toggle = args.iter().any(|a| a.to_string_lossy() == "--toggle");
        let mut guard = state_cl.borrow_mut();
        if guard.is_none() {
            let st = build_ui(app);
            *guard = Some(st);
        }
        if let Some(st) = guard.as_ref() {
            let next_vis = if toggle { !st.window.is_visible() } else { true };
            if next_vis {
                st.refresh_status();
                let dnd = mako::read_dnd().unwrap_or(false);
                if dnd {
                    st.dnd_btn.add_css_class("active");
                } else {
                    st.dnd_btn.remove_css_class("active");
                }
                let weak = Rc::downgrade(st);
                glib::MainContext::default().spawn_local(async move {
                    let players = media::list_players().await;
                    if let Some(s) = weak.upgrade() {
                        s.update_media(&players);
                    }
                });
            }
            st.window.set_visible(next_vis);
            if next_vis {
                st.window.present();
            }
        }
        0.into()
    });

    app.run()
}
