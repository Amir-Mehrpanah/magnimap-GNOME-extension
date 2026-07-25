mod actions;
mod conflict;
mod ipc_client;
mod shortcut_row;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;

const APP_ID: &str = "io.github.zoomwm.Settings";

fn main() -> adw::glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run()
}

fn build_ui(app: &adw::Application) {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("zoomwm Settings")
        .default_width(480)
        .default_height(640)
        .build();

    let toolbar_view = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    toolbar_view.add_top_bar(&header);

    match ipc_client::query_config() {
        Ok(Some((keymap, _geometry))) => {
            let save_button = gtk::Button::builder()
                .label("Save")
                .css_classes(["suggested-action"])
                .sensitive(false)
                .build();
            header.pack_end(&save_button);

            let bindings = Rc::new(RefCell::new(keymap));
            let page = build_page(&window, bindings.clone(), save_button.clone());
            toolbar_view.set_content(Some(&page));

            let window_for_save = window.clone();
            save_button.connect_clicked(move |button| match save(&bindings.borrow()) {
                Ok(()) => button.set_sensitive(false),
                Err(message) => show_error_toast(&window_for_save, &message),
            });
        }
        Ok(None) => {
            toolbar_view.set_content(Some(&placeholder(
                "zoomwm isn't running",
                "Start zoomwm, then reopen this window to edit its keyboard shortcuts.",
            )));
        }
        Err(message) => {
            toolbar_view.set_content(Some(&placeholder(
                "Couldn't read zoomwm's configuration",
                &message,
            )));
        }
    }

    window.set_content(Some(&toolbar_view));
    window.present();
}

fn build_page(
    window: &adw::ApplicationWindow,
    bindings: Rc<RefCell<BTreeMap<String, String>>>,
    save_button: gtk::Button,
) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();

    for &group_name in actions::GROUPS {
        let group = adw::PreferencesGroup::builder().title(group_name).build();
        for action in actions::ACTIONS.iter().filter(|a| a.group == group_name) {
            let save_button = save_button.clone();
            let on_change: Rc<dyn Fn()> = Rc::new(move || save_button.set_sensitive(true));
            let row = shortcut_row::build_row(window, action, bindings.clone(), on_change);
            group.add(&row);
        }
        page.add(&group);
    }

    page
}

fn placeholder(title: &str, description: &str) -> adw::StatusPage {
    adw::StatusPage::builder()
        .icon_name("dialog-warning-symbolic")
        .title(title)
        .description(description)
        .build()
}

fn show_error_toast(window: &adw::ApplicationWindow, message: &str) {
    eprintln!("zoomwm-settings: failed to save config: {message}");
    let dialog = adw::AlertDialog::builder()
        .heading("Couldn't save")
        .body(message.to_string())
        .build();
    dialog.add_response("ok", "OK");
    dialog.present(Some(window));
}

/// Mirrors `crates/zoomwm/src/config.rs::config_path()` exactly (same XDG
/// fallback logic) — a small, deliberate duplication rather than a shared
/// crate for one six-line function; see the "packaging direction" note in
/// the plan for why the bigger pieces (the default keymap table) are *not*
/// duplicated this way.
fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    base.join("zoomwm").join("config.toml")
}

/// Writes only the `[keymap]` table, preserving any other top-level table
/// (e.g. `[geometry]`) already in the file — comments/formatting are not
/// preserved (round-tripping through `toml::Table` loses them), which is an
/// acceptable v1 tradeoff for a file this crate doesn't otherwise touch.
fn save(bindings: &BTreeMap<String, String>) -> Result<(), String> {
    let path = config_path();

    let mut doc: toml::Table = match std::fs::read_to_string(&path) {
        Ok(text) => text
            .parse()
            .map_err(|e| format!("parsing existing {}: {e}", path.display()))?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => toml::Table::new(),
        Err(err) => return Err(format!("reading {}: {err}", path.display())),
    };

    let keymap_table: toml::Table = bindings
        .iter()
        .map(|(name, binding)| (name.clone(), toml::Value::String(binding.clone())))
        .collect();
    doc.insert("keymap".to_string(), toml::Value::Table(keymap_table));

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("creating {}: {e}", parent.display()))?;
    }
    let text = toml::to_string_pretty(&doc).map_err(|e| format!("encoding config: {e}"))?;
    std::fs::write(&path, text).map_err(|e| format!("writing {}: {e}", path.display()))?;

    // Best-effort: the file is saved either way; zoomwm (if running) just
    // won't pick it up live until its next reload/restart.
    let _ = ipc_client::reload_config();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // One test covering both scenarios sequentially (not two separate
    // `#[test]` fns) — `XDG_CONFIG_HOME` is process-global env state, and
    // cargo's default test harness runs tests in parallel threads, so two
    // tests each setting/unsetting it would race.
    #[test]
    fn save_writes_keymap_and_preserves_existing_geometry() {
        let dir = std::env::temp_dir().join(format!("zoomwm-settings-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("XDG_CONFIG_HOME", &dir);

        // Fresh save: no file exists yet.
        let mut bindings = BTreeMap::new();
        bindings.insert("zoom_in".to_string(), "Super+Alt+=".to_string());
        save(&bindings).unwrap();

        let path = config_path();
        let saved: toml::Table = std::fs::read_to_string(&path).unwrap().parse().unwrap();
        assert_eq!(saved["keymap"]["zoom_in"].as_str(), Some("Super+Alt+="));

        // Simulate a pre-existing [geometry] section (e.g. hand-edited)
        // that a re-save must not clobber.
        let mut with_geometry: toml::Table =
            std::fs::read_to_string(&path).unwrap().parse().unwrap();
        let mut geometry = toml::Table::new();
        geometry.insert("k_step".to_string(), toml::Value::Float(0.9));
        with_geometry.insert("geometry".to_string(), toml::Value::Table(geometry));
        std::fs::write(&path, toml::to_string_pretty(&with_geometry).unwrap()).unwrap();

        // Re-save with a different binding.
        bindings.insert("zoom_in".to_string(), "Super+Alt+Z".to_string());
        save(&bindings).unwrap();

        let final_doc: toml::Table = std::fs::read_to_string(&path).unwrap().parse().unwrap();
        assert_eq!(final_doc["keymap"]["zoom_in"].as_str(), Some("Super+Alt+Z"));
        assert_eq!(final_doc["geometry"]["k_step"].as_float(), Some(0.9));

        std::env::remove_var("XDG_CONFIG_HOME");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
