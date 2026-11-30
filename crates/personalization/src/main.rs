mod config;

use gtk::{gdk, gio, glib, prelude::*};
use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

fn runtime_tokens_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        });
    base.join("pixel-niri/tokens.css")
}

fn hype_control(args: &[&str]) -> Result<String, String> {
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

fn current_active_wallpaper() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state")
        });
    fs::canonicalize(base.join("niri/current_wallpaper")).ok()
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
    if let Ok(custom) = fs::read_to_string(runtime_tokens_path()) {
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

fn update_swatches(box_w: &gtk::Box, path: &Path) {
    while let Some(c) = box_w.first_child() {
        box_w.remove(&c);
    }
    let Some(path_str) = path.to_str() else { return };
    let Ok(json_str) = hype_control(&["theme", "preview", path_str]) else { return };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&json_str) else { return };
    let mode_key = val
        .get("resolved_mode")
        .and_then(|v| v.as_str())
        .unwrap_or("dark");
    let Some(pal) = val.get(mode_key) else { return };
    for key in ["primary", "primary_container", "secondary_container", "tertiary_container"] {
        if let Some(hex) = pal.get(key).and_then(|v| v.as_str())
            && let Ok(rgba) = gdk::RGBA::parse(hex)
        {
            let dot = gtk::DrawingArea::new();
            dot.set_content_width(34);
            dot.set_content_height(34);
            dot.set_draw_func(move |_, cr, w, h| {
                let r = (w.min(h) as f64) / 2.0;
                cr.arc(w as f64 / 2.0, h as f64 / 2.0, r - 1.0, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(
                    f64::from(rgba.red()),
                    f64::from(rgba.green()),
                    f64::from(rgba.blue()),
                    f64::from(rgba.alpha()),
                );
                let _ = cr.fill();
            });
            box_w.append(&dot);
        }
    }
}

fn build_ui(app: &gtk::Application, runtime_provider: &gtk::CssProvider) {
    load_styles(runtime_provider);
    let cfg = Rc::new(RefCell::new(config::load()));
    let selected_wp = Rc::new(RefCell::new(current_active_wallpaper()));

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Wallpaper & style")
        .default_width(920)
        .default_height(600)
        .build();
    window.set_widget_name("pixel-style-window");

    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);

    // Left Sidebar: Live Preview
    let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 14);
    sidebar.add_css_class("style-sidebar");
    sidebar.set_size_request(310, -1);

    let title = gtk::Label::new(Some("Wallpaper & style"));
    title.add_css_class("headline-medium");
    title.set_xalign(0.0);
    sidebar.append(&title);

    let preview_frame = gtk::Box::new(gtk::Orientation::Vertical, 8);
    preview_frame.add_css_class("style-preview-frame");
    let preview_pic = gtk::Picture::new();
    preview_pic.set_size_request(260, 170);
    preview_pic.set_content_fit(gtk::ContentFit::Cover);
    if let Some(active) = selected_wp.borrow().as_ref() {
        preview_pic.set_filename(Some(active));
    }
    let preview_name = gtk::Label::new(Some("No wallpaper selected"));
    preview_name.add_css_class("caption");
    preview_name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    preview_frame.append(&preview_pic);
    preview_frame.append(&preview_name);
    sidebar.append(&preview_frame);

    let swatch_lbl = gtk::Label::new(Some("Material You Palette Preview"));
    swatch_lbl.add_css_class("label-large");
    swatch_lbl.set_xalign(0.0);
    sidebar.append(&swatch_lbl);

    let swatch_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    if let Some(active) = selected_wp.borrow().as_ref() {
        update_swatches(&swatch_row, active);
    }
    sidebar.append(&swatch_row);

    let apply_btn = gtk::Button::with_label("Apply Wallpaper & Theme");
    apply_btn.add_css_class("pixel-btn-primary");
    sidebar.append(&apply_btn);

    let status_lbl = gtk::Label::new(None);
    status_lbl.add_css_class("caption");
    status_lbl.set_wrap(true);
    status_lbl.set_xalign(0.0);
    sidebar.append(&status_lbl);

    root.append(&sidebar);

    // Right Main Content
    let main_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    main_box.set_hexpand(true);
    main_box.set_margin_top(16);
    main_box.set_margin_bottom(16);
    main_box.set_margin_start(16);
    main_box.set_margin_end(16);

    let tabs_bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let stack = gtk::Stack::new();
    stack.set_vexpand(true);
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_transition_duration(180);

    // Tab 1: Gallery
    let gallery_page = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let search = gtk::Entry::new();
    search.add_css_class("pixel-search");
    search.set_hexpand(true);
    search.set_placeholder_text(Some("Search wallpapers..."));

    let cat_combo = gtk::DropDown::from_strings(&["All", "Imported"]);
    let import_btn = gtk::Button::with_label("Import...");
    import_btn.add_css_class("pixel-btn-secondary");
    let remove_btn = gtk::Button::with_label("Remove");
    remove_btn.add_css_class("pixel-btn-secondary");
    remove_btn.set_tooltip_text(Some("Remove from gallery without deleting original file"));

    toolbar.append(&search);
    toolbar.append(&cat_combo);
    toolbar.append(&import_btn);
    toolbar.append(&remove_btn);
    gallery_page.append(&toolbar);

    let scroll = gtk::ScrolledWindow::builder().vexpand(true).build();
    let flow = gtk::FlowBox::new();
    flow.set_valign(gtk::Align::Start);
    flow.set_max_children_per_line(4);
    flow.set_selection_mode(gtk::SelectionMode::None);
    flow.set_row_spacing(10);
    flow.set_column_spacing(10);
    scroll.set_child(Some(&flow));
    gallery_page.append(&scroll);

    // Tab 2: Colors & Theme
    let colors_page = gtk::Box::new(gtk::Orientation::Vertical, 12);

    let mode_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    mode_card.add_css_class("style-section-card");
    let mode_title = gtk::Label::new(Some("Appearance Mode"));
    mode_title.add_css_class("title-medium");
    mode_title.set_xalign(0.0);
    let mode_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    for (lbl, val) in [("Light", "light"), ("Dark", "dark"), ("Auto", "auto")] {
        let b = gtk::Button::with_label(lbl);
        b.add_css_class("pixel-btn-secondary");
        let rp = runtime_provider.clone();
        let st = status_lbl.clone();
        b.connect_clicked(move |_| {
            match hype_control(&["theme", "set-mode", val]) {
                Ok(msg) => {
                    if let Ok(custom) = fs::read_to_string(runtime_tokens_path()) {
                        rp.load_from_string(&custom);
                    }
                    st.set_text(msg.trim());
                }
                Err(e) => st.set_text(&e),
            }
        });
        mode_row.append(&b);
    }
    mode_card.append(&mode_title);
    mode_card.append(&mode_row);
    colors_page.append(&mode_card);

    let accent_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    accent_card.add_css_class("style-section-card");
    let accent_title = gtk::Label::new(Some("Colour Palette"));
    accent_title.add_css_class("title-medium");
    accent_title.set_xalign(0.0);
    let accent_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    for (lbl, val) in [
        ("Wallpaper", "wallpaper"),
        ("Blue", "blue"),
        ("Purple", "purple"),
        ("Green", "green"),
        ("Neutral", "neutral"),
    ] {
        let b = gtk::Button::with_label(lbl);
        b.add_css_class("pixel-btn-secondary");
        let rp = runtime_provider.clone();
        let st = status_lbl.clone();
        b.connect_clicked(move |_| {
            match hype_control(&["theme", "set-accent", val]) {
                Ok(msg) => {
                    if let Ok(custom) = fs::read_to_string(runtime_tokens_path()) {
                        rp.load_from_string(&custom);
                    }
                    st.set_text(msg.trim());
                }
                Err(e) => st.set_text(&e),
            }
        });
        accent_row.append(&b);
    }
    accent_card.append(&accent_title);
    accent_card.append(&accent_row);
    colors_page.append(&accent_card);

    let sched_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    sched_card.add_css_class("style-section-card");
    let sched_title = gtk::Label::new(Some("Automatic Schedule (Light / Dark Hour)"));
    sched_title.add_css_class("title-medium");
    sched_title.set_xalign(0.0);
    let sched_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let light_spin = gtk::SpinButton::with_range(0.0, 23.0, 1.0);
    light_spin.set_value(7.0);
    let dark_spin = gtk::SpinButton::with_range(0.0, 23.0, 1.0);
    dark_spin.set_value(19.0);
    let sched_save = gtk::Button::with_label("Save Schedule");
    sched_save.add_css_class("pixel-btn-primary");
    let st = status_lbl.clone();
    let ls = light_spin.clone();
    let ds = dark_spin.clone();
    sched_save.connect_clicked(move |_| {
        let l = (ls.value() as u8).to_string();
        let d = (ds.value() as u8).to_string();
        match hype_control(&["theme", "set-schedule", &l, &d]) {
            Ok(msg) => st.set_text(msg.trim()),
            Err(e) => st.set_text(&e),
        }
    });
    sched_row.append(&gtk::Label::new(Some("Light:")));
    sched_row.append(&light_spin);
    sched_row.append(&gtk::Label::new(Some("Dark:")));
    sched_row.append(&dark_spin);
    sched_row.append(&sched_save);
    sched_card.append(&sched_title);
    sched_card.append(&sched_row);
    colors_page.append(&sched_card);

    // Tab 3: Display & Slideshow
    let display_page = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let scale_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    scale_card.add_css_class("style-section-card");
    let scale_title = gtk::Label::new(Some("Wallpaper Scaling & Source"));
    scale_title.add_css_class("title-medium");
    scale_title.set_xalign(0.0);
    let scale_drop = gtk::DropDown::from_strings(&["crop", "fit", "no", "stretch"]);
    let dir_entry = gtk::Entry::new();
    dir_entry.add_css_class("pixel-input");
    dir_entry.set_text(&cfg.borrow().wallpaper_dir);
    let save_disp = gtk::Button::with_label("Save Display Settings");
    save_disp.add_css_class("pixel-btn-primary");
    scale_card.append(&scale_title);
    scale_card.append(&scale_drop);
    scale_card.append(&dir_entry);
    scale_card.append(&save_disp);
    display_page.append(&scale_card);

    let slide_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    slide_card.add_css_class("style-section-card");
    let slide_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let slide_lbl = gtk::Label::new(Some("Enable Wallpaper Slideshow"));
    slide_lbl.set_hexpand(true);
    slide_lbl.set_xalign(0.0);
    let slide_switch = gtk::Switch::new();
    slide_switch.set_active(cfg.borrow().slideshow_enabled);
    slide_row.append(&slide_lbl);
    slide_row.append(&slide_switch);
    let next_slide_btn = gtk::Button::with_label("Next Slideshow Wallpaper");
    next_slide_btn.add_css_class("pixel-btn-secondary");
    let st = status_lbl.clone();
    next_slide_btn.connect_clicked(move |_| match hype_control(&["wallpaper", "slideshow-next"]) {
        Ok(_) => st.set_text("Applied next slideshow wallpaper"),
        Err(e) => st.set_text(&e),
    });
    slide_card.append(&slide_row);
    slide_card.append(&next_slide_btn);
    display_page.append(&slide_card);

    stack.add_named(&gallery_page, Some("gallery"));
    stack.add_named(&colors_page, Some("colors"));
    stack.add_named(&display_page, Some("display"));

    let mut tab_btns = Vec::new();
    for (id, label) in [
        ("gallery", "Wallpapers"),
        ("colors", "Colors & Theme"),
        ("display", "Display & Slideshow"),
    ] {
        let btn = gtk::Button::with_label(label);
        btn.add_css_class("style-tab");
        if id == "gallery" {
            btn.add_css_class("active");
        }
        tabs_bar.append(&btn);
        tab_btns.push((id, btn));
    }
    let tab_btns = Rc::new(tab_btns);
    for (id, btn) in tab_btns.iter() {
        let stack = stack.clone();
        let tab_btns = tab_btns.clone();
        let target = *id;
        btn.connect_clicked(move |_| {
            stack.set_visible_child_name(target);
            for (tid, b) in tab_btns.iter() {
                if *tid == target {
                    b.add_css_class("active");
                } else {
                    b.remove_css_class("active");
                }
            }
        });
    }

    main_box.append(&tabs_bar);
    main_box.append(&stack);
    root.append(&main_box);
    window.set_child(Some(&root));

    // Populate gallery
    let rebuild_gallery: Rc<dyn Fn()> = {
        let cfg = cfg.clone();
        let flow = flow.clone();
        let search = search.clone();
        let cat_combo = cat_combo.clone();
        let selected_wp = selected_wp.clone();
        let preview_pic = preview_pic.clone();
        let preview_name = preview_name.clone();
        let swatch_row = swatch_row.clone();
        Rc::new(move || {
            while let Some(c) = flow.first_child() {
                flow.remove(&c);
            }
            let c = cfg.borrow();
            let q = search.text().to_ascii_lowercase();
            let imported_only = cat_combo.selected() == 1;
            let active = current_active_wallpaper();

            for (path, is_imported) in config::collect_gallery(&c) {
                if imported_only && !is_imported {
                    continue;
                }
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default()
                    .to_string();
                if !q.is_empty() && !name.to_ascii_lowercase().contains(&q) {
                    continue;
                }
                let card = gtk::Button::new();
                card.add_css_class("style-thumb-card");
                if selected_wp.borrow().as_ref() == Some(&path) {
                    card.add_css_class("selected");
                }
                let inner = gtk::Box::new(gtk::Orientation::Vertical, 4);
                let pic = gtk::Picture::for_filename(&path);
                pic.set_size_request(128, 86);
                pic.set_content_fit(gtk::ContentFit::Cover);
                let lbl = gtk::Label::new(Some(&name));
                lbl.add_css_class("caption");
                lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
                lbl.set_max_width_chars(16);
                inner.append(&pic);
                inner.append(&lbl);
                if active.as_ref() == Some(&path) {
                    let badge = gtk::Label::new(Some("Active"));
                    badge.add_css_class("style-active-badge");
                    inner.append(&badge);
                }
                card.set_child(Some(&inner));

                let p_clone = path.clone();
                let n_clone = name.clone();
                let selected_wp = selected_wp.clone();
                let preview_pic = preview_pic.clone();
                let preview_name = preview_name.clone();
                let swatch_row = swatch_row.clone();
                card.connect_clicked(move |_| {
                    *selected_wp.borrow_mut() = Some(p_clone.clone());
                    preview_pic.set_filename(Some(&p_clone));
                    preview_name.set_text(&n_clone);
                    update_swatches(&swatch_row, &p_clone);
                });
                flow.insert(&card, -1);
            }
        })
    };
    rebuild_gallery();

    let rg = rebuild_gallery.clone();
    search.connect_changed(move |_| rg());
    let rg = rebuild_gallery.clone();
    cat_combo.connect_selected_notify(move |_| rg());

    // Apply Wallpaper & Theme
    let sw = selected_wp.clone();
    let st = status_lbl.clone();
    let rp = runtime_provider.clone();
    let rg = rebuild_gallery.clone();
    apply_btn.connect_clicked(move |_| {
        let Some(path) = sw.borrow().clone() else {
            st.set_text("Select a wallpaper first");
            return;
        };
        let Some(p_str) = path.to_str() else { return };
        match hype_control(&["wallpaper", p_str]) {
            Ok(_) => {
                if let Ok(custom) = fs::read_to_string(runtime_tokens_path()) {
                    rp.load_from_string(&custom);
                }
                st.set_text("Wallpaper & Material You palette applied");
                rg();
            }
            Err(e) => st.set_text(&e),
        }
    });

    // Remove from gallery (non-destructive)
    let sw = selected_wp.clone();
    let cfg_rm = cfg.clone();
    let rg = rebuild_gallery.clone();
    let st = status_lbl.clone();
    remove_btn.connect_clicked(move |_| {
        if let Some(path) = sw.borrow().clone() {
            cfg_rm
                .borrow_mut()
                .hidden_wallpapers
                .push(path.to_string_lossy().into_owned());
            let _ = config::save(&cfg_rm.borrow());
            st.set_text("Removed from gallery (original file kept)");
            rg();
        }
    });

    // Import wallpaper
    let win_ref = window.clone();
    let cfg_imp = cfg.clone();
    let rg = rebuild_gallery.clone();
    import_btn.connect_clicked(move |_| {
        let dialog = gtk::FileDialog::builder().title("Import Wallpaper").build();
        let cfg_imp = cfg_imp.clone();
        let rg = rg.clone();
        dialog.open(Some(&win_ref), None::<&gio::Cancellable>, move |res| {
            if let Ok(file) = res
                && let Some(path) = file.path()
            {
                cfg_imp
                    .borrow_mut()
                    .extra_wallpapers
                    .push(path.to_string_lossy().into_owned());
                let _ = config::save(&cfg_imp.borrow());
                rg();
            }
        });
    });

    // Save Display Settings
    let cfg_disp = cfg.clone();
    let st = status_lbl.clone();
    let rg = rebuild_gallery.clone();
    save_disp.connect_clicked(move |_| {
        let mut c = cfg_disp.borrow_mut();
        c.wallpaper_dir = dir_entry.text().to_string();
        c.slideshow_enabled = slide_switch.is_active();
        c.scaling_mode = match scale_drop.selected() {
            1 => "fit",
            2 => "no",
            3 => "stretch",
            _ => "crop",
        }
        .into();
        match config::save(&c) {
            Ok(()) => {
                st.set_text("Saved personalization settings");
                rg();
            }
            Err(e) => st.set_text(&e),
        }
    });

    window.present();
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--check") {
        println!("Pixel Personalization GTK4 target ready");
        return glib::ExitCode::SUCCESS;
    }

    let app = gtk::Application::new(
        Some("dev.pixel_niri.Personalization"),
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
