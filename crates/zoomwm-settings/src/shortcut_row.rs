//! The "click to capture a new binding" row. There's no ready-made
//! editable-accelerator widget in gtk4/libadwaita at any version (confirmed
//! during research) — GNOME's own Settings app hand-rolls exactly this
//! pattern (a row + a temporary `EventControllerKey` + a label), which is
//! what this does too. `Adw::ShortcutLabel` (a nicer *display* widget for
//! the captured binding) needs libadwaita >=1.8; this crate's floor is 1.5,
//! so the binding is just shown as plain text in the row's subtitle.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gdk;

use crate::actions::ActionInfo;
use crate::conflict;

/// `binding -> canonical "Mod+Mod+Key"` string this crate produces, in the
/// same format (and modifier order: Super, Ctrl, Alt, Shift) `zoomwm`'s
/// `keymap.rs` parses — case/order don't matter to that parser, but a fixed
/// order here keeps what's displayed and written predictable.
fn binding_string(keyval: gdk::Key, state: gdk::ModifierType) -> Option<String> {
    if !gtk::accelerator_valid(keyval, state) {
        // Bare modifier keys (Shift_L, Control_L, ...) are not valid
        // accelerators on their own — keep listening instead of accepting
        // a binding that's just "Alt".
        return None;
    }
    let name = keyval.name()?;
    let mut parts = Vec::new();
    if state.contains(gdk::ModifierType::SUPER_MASK) {
        parts.push("Super".to_string());
    }
    if state.contains(gdk::ModifierType::CONTROL_MASK) {
        parts.push("Ctrl".to_string());
    }
    if state.contains(gdk::ModifierType::ALT_MASK) {
        parts.push("Alt".to_string());
    }
    if state.contains(gdk::ModifierType::SHIFT_MASK) {
        parts.push("Shift".to_string());
    }
    parts.push(name.to_string());
    Some(parts.join("+"))
}

pub fn build_row(
    window: &adw::ApplicationWindow,
    action: &'static ActionInfo,
    bindings: Rc<RefCell<BTreeMap<String, String>>>,
    on_change: Rc<dyn Fn()>,
) -> adw::ActionRow {
    let current = bindings
        .borrow()
        .get(action.name)
        .cloned()
        .unwrap_or_default();

    let row = adw::ActionRow::builder()
        .title(action.title)
        .subtitle(if current.is_empty() {
            "Not bound".to_string()
        } else {
            current
        })
        .build();

    let button = gtk::Button::builder()
        .label("Change")
        .valign(gtk::Align::Center)
        .build();
    row.add_suffix(&button);
    row.set_activatable_widget(Some(&button));

    let window = window.clone();
    let row_for_capture = row.clone();
    button.connect_clicked(move |button_ref| {
        let button = button_ref.clone();
        button.set_label("Press a key\u{2026} (Esc to cancel)");
        button.set_sensitive(false);

        let controller = gtk::EventControllerKey::new();
        // Keep the key events out of any other widget while capturing —
        // `Capture` phase means this controller sees the event first.
        controller.set_propagation_phase(gtk::PropagationPhase::Capture);

        let window_for_remove = window.clone();
        let row = row_for_capture.clone();
        let bindings = bindings.clone();
        let on_change = on_change.clone();
        // `RefCell` so the (single) controller can remove itself from
        // inside its own signal handler once a key is captured.
        let controller_cell: Rc<RefCell<Option<gtk::EventControllerKey>>> =
            Rc::new(RefCell::new(None));
        let controller_cell_for_handler = controller_cell.clone();

        controller.connect_key_pressed(move |_, keyval, _keycode, state| {
            if keyval == gdk::Key::Escape {
                button.set_label("Change");
                button.set_sensitive(true);
                if let Some(c) = controller_cell_for_handler.borrow_mut().take() {
                    window_for_remove.remove_controller(&c);
                }
                return gtk::glib::Propagation::Stop;
            }

            let Some(new_binding) = binding_string(keyval, state) else {
                return gtk::glib::Propagation::Stop; // still listening (bare modifier)
            };

            let conflict_name = bindings
                .borrow()
                .iter()
                .find(|(name, binding)| **name != action.name && binding.as_str() == new_binding)
                .map(|(name, _)| name.clone());

            let commit = {
                let row = row.clone();
                let bindings = bindings.clone();
                let on_change = on_change.clone();
                let new_binding = new_binding.clone();
                let conflict_name = conflict_name.clone();
                move || {
                    if let Some(other) = &conflict_name {
                        bindings.borrow_mut().remove(other);
                    }
                    bindings
                        .borrow_mut()
                        .insert(action.name.to_string(), new_binding.clone());
                    row.set_subtitle(&new_binding);
                    on_change();
                }
            };

            button.set_label("Change");
            button.set_sensitive(true);
            if let Some(c) = controller_cell_for_handler.borrow_mut().take() {
                window_for_remove.remove_controller(&c);
            }

            match conflict_name {
                Some(other) => conflict::confirm_overwrite(&window_for_remove, &other, commit),
                None => commit(),
            }

            gtk::glib::Propagation::Stop
        });

        window.add_controller(controller.clone());
        *controller_cell.borrow_mut() = Some(controller);
    });

    row
}
