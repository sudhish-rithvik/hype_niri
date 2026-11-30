mod apps;
mod niri;

use gtk::{gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{
    cell::RefCell,
    fs,
    path::PathBuf,
    process::Command,
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

fn runtime_tokens_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        });
    base.join("pixel-niri/tokens.css")
}

fn load_styles(runtime_provider: &gtk::CssProvider) -> Result<(), String> {
    let display = gdk::Display::default().ok_or("No GDK display available")?;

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

    let dock_css = gtk::CssProvider::new();
    let errors = Rc::new(RefCell::new(Vec::new()));
    let found = errors.clone();
    dock_css.connect_parsing_error(move |_, _, error| {
        found.borrow_mut().push(error.to_string());
    });
    dock_css.load_from_string(include_str!("../style.css"));
    if !errors.borrow().is_empty() {
        return Err(errors.borrow().join("\n"));
    }
    gtk::style_context_add_provider_for_display(
        &display,
        &dock_css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 2,
    );
    Ok(())
}

fn launch_launcher() {
    let home = std::env::var_os("HOME").unwrap_or_default();
    let script = PathBuf::from(home).join(".config/scripts/hype-control");
    let program = if script.is_file() {
        script
    } else {
        PathBuf::from("hype-control")
    };
    let _ = Command::new(program).arg("app-launcher").spawn();
}

fn rebuild_dock(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }

    let launcher = gtk::Button::new();
    launcher.add_css_class("dock-launcher");
    launcher.set_tooltip_text(Some("Pixel Launcher (Super+A)"));
    let grid_icon = gtk::Image::from_icon_name("view-app-grid-symbolic");
    grid_icon.set_pixel_size(22);
    launcher.set_child(Some(&grid_icon));
    launcher.connect_clicked(|_| launch_launcher());
    container.append(&launcher);

    let divider = gtk::Box::new(gtk::Orientation::Vertical, 0);
    divider.add_css_class("dock-divider");
    container.append(&divider);

    let favorites = apps::load_favorites();
    let windows = niri::fetch_windows();
    let items = apps::build_items(&favorites, &windows);

    for item in items {
        let item_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        item_box.add_css_class("dock-item-box");
        item_box.set_valign(gtk::Align::Center);

        let button = gtk::Button::new();
        button.add_css_class("dock-item");
        if item.is_focused {
            button.add_css_class("focused");
        }
        button.set_tooltip_text(Some(&item.label));

        let image = match &item.icon {
            Some(gicon) => gtk::Image::from_gicon(gicon),
            None => gtk::Image::from_icon_name("application-x-executable"),
        };
        image.set_pixel_size(28);
        button.set_child(Some(&image));

        let window_ids = item.window_ids.clone();
        let app = item.app.clone();
        button.connect_clicked(move |_| {
            if let Some(&id) = window_ids.first() {
                niri::focus_window(id);
            } else if let Some(app_info) = &app {
                let _ = app_info.launch(&[], None::<&gio::AppLaunchContext>);
            }
        });

        let indicator = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        indicator.add_css_class("dock-indicator");
        indicator.set_halign(gtk::Align::Center);
        if !item.window_ids.is_empty() {
            indicator.add_css_class("running");
        }
        if item.is_focused {
            indicator.add_css_class("focused");
        }

        item_box.append(&button);
        item_box.append(&indicator);
        container.append(&item_box);
    }
}

fn build_ui(app: &gtk::Application, runtime_provider: &gtk::CssProvider) {
    if let Err(error) = load_styles(runtime_provider) {
        eprintln!("pixel-dock style error: {error}");
    }

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Pixel Dock")
        .build();
    window.set_widget_name("pixel-dock-window");

    window.init_layer_shell();
    window.set_namespace(Some("pixel-dock"));
    window.set_layer(Layer::Top);
    window.set_anchor(Edge::Bottom, true);
    window.set_margin(Edge::Bottom, 4);
    window.set_exclusive_zone(68);
    window.set_keyboard_mode(KeyboardMode::None);

    let dock_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    dock_box.set_widget_name("pixel-dock");
    rebuild_dock(&dock_box);
    window.set_child(Some(&dock_box));

    let (tx, rx) = mpsc::channel::<()>();
    niri::spawn_event_listener(move || {
        let _ = tx.send(());
    });

    let weak_box = dock_box.downgrade();
    glib::timeout_add_local(Duration::from_millis(80), move || {
        let mut dirty = false;
        while rx.try_recv().is_ok() {
            dirty = true;
        }
        if dirty
            && let Some(container) = weak_box.upgrade()
        {
            rebuild_dock(&container);
        }
        glib::ControlFlow::Continue
    });

    window.present();
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|arg| arg == "--check") {
        println!("Pixel Dock GTK4 and layer-shell target ready");
        return glib::ExitCode::SUCCESS;
    }

    if gtk::init().is_err() || !gtk4_layer_shell::is_supported() {
        eprintln!("Pixel Dock requires a Wayland session with layer-shell support.");
        return glib::ExitCode::FAILURE;
    }

    let app = gtk::Application::new(
        Some("dev.pixel_niri.Dock"),
        gio::ApplicationFlags::HANDLES_COMMAND_LINE,
    );
    let runtime_provider = gtk::CssProvider::new();
    let provider_for_activate = runtime_provider.clone();

    app.connect_activate(move |app| {
        if app.windows().is_empty() {
            build_ui(app, &provider_for_activate);
        }
    });

    app.connect_command_line(|app, command| {
        let args = command.arguments();
        if args.get(1).and_then(|s| s.to_str()) == Some("--quit") {
            app.quit();
        } else {
            app.activate();
        }
        glib::ExitCode::SUCCESS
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
