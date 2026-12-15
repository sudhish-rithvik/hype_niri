use crate::{Result, dialog, err, notify, runtime};
use gtk::{gio, glib, prelude::*};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, collections::HashSet, fs, path::PathBuf, process::Command, rc::Rc};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct LauncherHistory {
    recent: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct FavoritesFile {
    #[serde(default)]
    favorites: Vec<String>,
}

fn history_path() -> PathBuf {
    runtime::state_dir().join("pixel-niri/launcher-history.json")
}

fn load_recent() -> Vec<String> {
    fs::read(history_path())
        .ok()
        .and_then(|b| serde_json::from_slice::<LauncherHistory>(&b).ok())
        .map(|h| h.recent)
        .unwrap_or_default()
}

fn record_recent(app_id: &str) {
    let mut recent = load_recent();
    recent.retain(|id| id != app_id);
    recent.insert(0, app_id.to_string());
    recent.truncate(24);
    if let Some(parent) = history_path().parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&LauncherHistory { recent }) {
        let _ = runtime::atomic_write(&history_path(), &bytes);
    }
}

fn load_favorites() -> HashSet<String> {
    for rel in ["pixel-niri/launcher.json", "pixel-niri/dock.json"] {
        let path = runtime::config_dir().join(rel);
        if let Ok(bytes) = fs::read(path)
            && let Ok(cfg) = serde_json::from_slice::<FavoritesFile>(&bytes)
            && !cfg.favorites.is_empty()
        {
            return cfg
                .favorites
                .into_iter()
                .map(|s| s.to_ascii_lowercase())
                .collect();
        }
    }
    [
        "alacritty.desktop",
        "brave-browser.desktop",
        "firefox.desktop",
        "org.gnome.nautilus.desktop",
        "code.desktop",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Category {
    All,
    Recent,
    Favorites,
    Dev,
    Internet,
    Media,
    System,
}

impl Category {
    const ALL: [Self; 7] = [
        Self::All,
        Self::Recent,
        Self::Favorites,
        Self::Dev,
        Self::Internet,
        Self::Media,
        Self::System,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Recent => "Recent",
            Self::Favorites => "Favorites",
            Self::Dev => "Dev",
            Self::Internet => "Internet",
            Self::Media => "Media",
            Self::System => "System",
        }
    }

    fn matches_app(self, app: &gio::AppInfo, recent: &[String], favs: &HashSet<String>) -> bool {
        let id = app.id().map(|s| s.to_ascii_lowercase()).unwrap_or_default();
        let cats = app
            .downcast_ref::<gio_unix::DesktopAppInfo>()
            .and_then(|d| d.categories())
            .map(|c| c.to_ascii_lowercase())
            .unwrap_or_default();
        match self {
            Self::All => true,
            Self::Recent => recent.iter().any(|r| r.eq_ignore_ascii_case(&id)),
            Self::Favorites => favs.contains(&id),
            Self::Dev => cats.contains("development"),
            Self::Internet => cats.contains("network") || cats.contains("webbrowser"),
            Self::Media => cats.contains("audiovideo") || cats.contains("graphics"),
            Self::System => cats.contains("system") || cats.contains("settings") || cats.contains("utility"),
        }
    }
}

pub fn filter_and_rank(
    apps: &[gio::AppInfo],
    query: &str,
    category: Category,
    recent: &[String],
    favs: &HashSet<String>,
) -> Vec<usize> {
    let q = query.trim().to_ascii_lowercase();
    let mut matches: Vec<(u8, usize, usize)> = apps
        .iter()
        .enumerate()
        .filter(|(_, app)| category.matches_app(app, recent, favs))
        .filter_map(|(idx, app)| {
            let name = app.display_name().to_ascii_lowercase();
            let desc = app
                .description()
                .map(|d| d.to_ascii_lowercase())
                .unwrap_or_default();
            let id = app.id().map(|s| s.to_ascii_lowercase()).unwrap_or_default();
            let text_score = if q.is_empty() {
                if recent.iter().any(|r| r.eq_ignore_ascii_case(&id)) {
                    0
                } else if favs.contains(&id) {
                    1
                } else {
                    2
                }
            } else if name.starts_with(&q) {
                0
            } else if name.contains(&q) {
                1
            } else if desc.contains(&q) || id.contains(&q) {
                2
            } else {
                return None;
            };
            let recency = recent
                .iter()
                .position(|r| r.eq_ignore_ascii_case(&id))
                .unwrap_or(usize::MAX);
            Some((text_score, recency, idx))
        })
        .collect();
    matches.sort_by_key(|&(score, recency, idx)| (score, recency, idx));
    matches.into_iter().map(|(_, _, idx)| idx).collect()
}

fn applications(category: Option<&str>) -> Vec<gio::AppInfo> {
    let mut apps: Vec<_> = gio::AppInfo::all()
        .into_iter()
        .filter(|app| app.should_show())
        .filter(|app| {
            category.is_none_or(|category| {
                app.downcast_ref::<gio_unix::DesktopAppInfo>()
                    .and_then(|app| app.categories())
                    .is_some_and(|categories| categories.split(';').any(|item| item == category))
            })
        })
        .collect();
    apps.sort_by_cached_key(|app| app.display_name().to_lowercase());
    apps
}

async fn choose(title: &str, apps: &[gio::AppInfo]) -> Result<()> {
    let Some(index) = dialog::choose_apps(title, apps).await? else {
        return Ok(());
    };
    apps[index].launch(&[], None::<&gio::AppLaunchContext>)?;
    Ok(())
}

pub async fn run() -> Result<()> {
    let apps = applications(None);
    let Some(window) = dialog::window("Spotlight Search", 640, 440)? else {
        return Ok(());
    };
    window.set_decorated(false);

    let recent = Rc::new(load_recent());
    let favs = Rc::new(load_favorites());
    let active_cat = Rc::new(RefCell::new(Category::All));
    let launched = Rc::new(RefCell::new(None::<usize>));

    let root = gtk::Box::new(gtk::Orientation::Vertical, 4);

    // Spotlight Search Bar
    let search_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    search_row.add_css_class("spotlight-bar");
    let search_icon = gtk::Image::from_icon_name("system-search-symbolic");
    search_icon.set_pixel_size(22);
    search_row.append(&search_icon);
    let search = gtk::Entry::new();
    search.add_css_class("spotlight-entry");
    search.set_hexpand(true);
    search.set_placeholder_text(Some("Spotlight Search"));
    let clear_btn = gtk::Button::from_icon_name("edit-clear-symbolic");
    clear_btn.add_css_class("launcher-chip");
    clear_btn.set_visible(false);
    clear_btn.set_tooltip_text(Some("Clear search"));
    search_row.append(&search);
    search_row.append(&clear_btn);
    root.append(&search_row);

    // Category filter chips
    let chips_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    chips_row.set_margin_start(14);
    chips_row.set_margin_end(14);
    chips_row.set_margin_top(6);
    let mut chip_btns = Vec::new();
    for cat in Category::ALL {
        let btn = gtk::Button::with_label(cat.label());
        btn.add_css_class("launcher-chip");
        if cat == Category::All {
            btn.add_css_class("active");
        }
        chips_row.append(&btn);
        chip_btns.push((cat, btn));
    }
    root.append(&chips_row);

    // List model + empty state
    let model = gio::ListStore::new::<glib::BoxedAnyObject>();
    let selection = gtk::SingleSelection::new(Some(model.clone()));
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let img = gtk::Image::new();
        img.set_pixel_size(32);
        img.set_size_request(32, 32);
        let text_box = gtk::Box::new(gtk::Orientation::Vertical, 1);
        text_box.set_hexpand(true);
        let name = gtk::Label::new(None);
        name.set_xalign(0.0);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let desc = gtk::Label::new(None);
        desc.set_xalign(0.0);
        desc.set_ellipsize(gtk::pango::EllipsizeMode::End);
        desc.set_opacity(0.72);
        text_box.append(&name);
        text_box.append(&desc);
        row.append(&img);
        row.append(&text_box);
        item.set_child(Some(&row));
    });
    let apps_for_bind = apps.clone();
    factory.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let idx = *item.item().unwrap().downcast_ref::<glib::BoxedAnyObject>().unwrap().borrow::<usize>();
        let app = &apps_for_bind[idx];
        let row = item.child().unwrap().downcast::<gtk::Box>().unwrap();
        let img = row.first_child().unwrap().downcast::<gtk::Image>().unwrap();
        let text_box = row.last_child().unwrap().downcast::<gtk::Box>().unwrap();
        let name = text_box.first_child().unwrap().downcast::<gtk::Label>().unwrap();
        let desc = text_box.last_child().unwrap().downcast::<gtk::Label>().unwrap();
        if let Some(icon) = app.icon() {
            img.set_from_gicon(&icon);
        } else {
            img.set_icon_name(Some("application-x-executable"));
        }
        name.set_text(&app.display_name());
        let d = app.description().map(|s| s.to_string()).unwrap_or_default();
        desc.set_text(&d);
        desc.set_visible(!d.is_empty());
    });

    let list = gtk::ListView::new(Some(selection.clone()), Some(factory));
    list.set_single_click_activate(true);
    let scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&list)
        .build();
    let empty_lbl = gtk::Label::new(Some("No matching applications"));
    empty_lbl.add_css_class("launcher-empty");
    empty_lbl.set_vexpand(true);
    empty_lbl.set_visible(false);
    root.append(&scroll);
    root.append(&empty_lbl);
    window.set_child(Some(&root));

    let populate = {
        let apps = apps.clone();
        let model = model.clone();
        let selection = selection.clone();
        let recent = recent.clone();
        let favs = favs.clone();
        let active_cat = active_cat.clone();
        let scroll = scroll.clone();
        let empty_lbl = empty_lbl.clone();
        let search = search.clone();
        let clear_btn = clear_btn.clone();
        Rc::new(move || {
            let q = search.text().to_string();
            clear_btn.set_visible(!q.is_empty());
            let indices = filter_and_rank(&apps, &q, *active_cat.borrow(), &recent, &favs);
            let objs: Vec<_> = indices.into_iter().map(glib::BoxedAnyObject::new).collect();
            model.splice(0, model.n_items(), &objs);
            let has_items = model.n_items() > 0;
            scroll.set_visible(has_items);
            empty_lbl.set_visible(!has_items);
            if has_items {
                selection.set_selected(0);
            }
        })
    };
    populate();

    // Clear search
    let s_ref = search.clone();
    clear_btn.connect_clicked(move |_| {
        s_ref.set_text("");
        s_ref.grab_focus();
    });

    // Category clicks
    let all_btns: Rc<Vec<(Category, gtk::Button)>> = Rc::new(chip_btns);
    for (cat, btn) in all_btns.iter() {
        let cat = *cat;
        let active_cat = active_cat.clone();
        let all_btns = all_btns.clone();
        let populate = populate.clone();
        btn.connect_clicked(move |_| {
            *active_cat.borrow_mut() = cat;
            for (c, b) in all_btns.iter() {
                if *c == cat {
                    b.add_css_class("active");
                } else {
                    b.remove_css_class("active");
                }
            }
            populate();
        });
    }

    let p = populate.clone();
    search.connect_changed(move |_| p());

    // Activate selected app
    let activate_selected = {
        let launched = launched.clone();
        let selection = selection.clone();
        let window = window.clone();
        Rc::new(move || {
            if let Some(obj) = selection.selected_item()
                && let Ok(boxed) = obj.downcast::<glib::BoxedAnyObject>()
            {
                let idx = *boxed.borrow::<usize>();
                *launched.borrow_mut() = Some(idx);
                window.close();
            }
        })
    };

    let act = activate_selected.clone();
    list.connect_activate(move |_, _| act());
    let act = activate_selected.clone();
    search.connect_activate(move |_| act());

    // Keyboard navigation
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let sel_nav = selection.clone();
    let list_nav = list.clone();
    let model_nav = model.clone();
    let win_nav = window.clone();
    keys.connect_key_pressed(move |_, key, _, _| {
        use gtk::gdk::Key;
        match key {
            Key::Escape => {
                win_nav.close();
                glib::Propagation::Stop
            }
            Key::Down | Key::Up => {
                let n = model_nav.n_items();
                if n > 0 {
                    let cur = sel_nav.selected();
                    let next = if key == Key::Down {
                        (cur + 1).min(n - 1)
                    } else {
                        cur.saturating_sub(1)
                    };
                    sel_nav.set_selected(next);
                    list_nav.scroll_to(next, gtk::ListScrollFlags::NONE, None);
                }
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    });
    window.add_controller(keys);

    dialog::show(&window, &search).await;
    if let Some(idx) = *launched.borrow() {
        let app = &apps[idx];
        if let Some(id) = app.id() {
            record_recent(&id);
        }
        app.launch(&[], None::<&gio::AppLaunchContext>)?;
    }
    Ok(())
}

pub(crate) async fn launch_copilot_editor() -> Result<()> {
    if let Some(code) = ["com.microsoft.VSCode.desktop", "code.desktop"]
        .into_iter()
        .find_map(gio_unix::DesktopAppInfo::new)
    {
        code.launch(&[], None::<&gio::AppLaunchContext>)?;
        return Ok(());
    }
    launch_default("editor").await
}

fn launch_preferred(kind: &str) -> Result<bool> {
    let Some(program) = glib::find_program_in_path(kind) else {
        if kind == "brave"
            && let Some(app) = ["brave-browser.desktop", "com.brave.Browser.desktop"]
                .into_iter()
                .find_map(gio_unix::DesktopAppInfo::new)
        {
            app.launch(&[], None::<&gio::AppLaunchContext>)?;
            return Ok(true);
        }
        return Ok(false);
    };
    if kind == "brave" {
        Command::new(program).spawn()?;
    } else {
        let Some(terminal) = glib::find_program_in_path("alacritty") else {
            return Ok(false);
        };
        Command::new(terminal).arg("-e").arg(program).spawn()?;
    }
    Ok(true)
}

pub async fn launch_default(kind: &str) -> Result<()> {
    let (preferred, kind) = match kind {
        "neovim" => (Some("nvim"), "editor"),
        "brave" => (Some("brave"), "browser"),
        "htop" => (Some("htop"), "monitor"),
        _ => (None, kind),
    };
    if let Some(preferred) = preferred
        && launch_preferred(preferred)?
    {
        return Ok(());
    }
    if kind == "color-picker" {
        return match Command::new("hyprpicker").arg("-a").spawn() {
            Ok(_) => Ok(()),
            Err(error) => {
                let message =
                    format!("Install the optional hyprpicker application to pick colors: {error}");
                let _ = notify::send(
                    0,
                    "Color picker unavailable",
                    &message,
                    None,
                    "applications",
                )
                .await;
                Err(err(message))
            }
        };
    }
    let default = match kind {
        "browser" => gio::AppInfo::default_for_uri_scheme("https")
            .or_else(|| gio::AppInfo::default_for_uri_scheme("http")),
        "editor" => gio::AppInfo::default_for_type("text/plain", false),
        "monitor" | "audio" => None,
        _ => {
            return Err(err(
                "Usage: launch-default browser|editor|monitor|audio|color-picker|neovim|brave|htop",
            ));
        }
    };
    if let Some(app) = default {
        app.launch(&[], None::<&gio::AppLaunchContext>)?;
        return Ok(());
    }
    let (title, category) = match kind {
        "browser" => ("Web browser", "WebBrowser"),
        "editor" => ("Text editor", "TextEditor"),
        "monitor" => ("System monitor", "Monitor"),
        _ => ("Audio controls", "Mixer"),
    };
    let apps = applications(Some(category));
    if apps.len() == 1 {
        apps[0].launch(&[], None::<&gio::AppLaunchContext>)?;
    } else if !apps.is_empty() {
        choose(title, &apps).await?;
    } else {
        let message = format!(
            "Install an application for {title} or choose one in the application launcher."
        );
        let _ = notify::send(
            0,
            "No application configured",
            &message,
            None,
            "applications",
        )
        .await;
        return Err(err(message));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_history_round_trips_in_temp_state() {
        let dir = tempfile::tempdir().unwrap();
        unsafe {
            std::env::set_var("XDG_STATE_HOME", dir.path());
        }
        record_recent("Alacritty.desktop");
        record_recent("firefox.desktop");
        record_recent("Alacritty.desktop");
        let recents = load_recent();
        assert_eq!(recents, vec!["Alacritty.desktop", "firefox.desktop"]);
    }
}
