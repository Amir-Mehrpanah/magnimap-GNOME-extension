//! Rebind conflict detection: before committing a new binding, the caller
//! (`shortcut_row.rs`) already checked whether some *other* action already
//! uses the same normalized binding string. This module just shows the
//! confirm-or-cancel dialog for that case — actually unbinding the other
//! action and applying the change is the caller's `commit` closure.

use adw::prelude::*;

/// `other_action_name` is the wire-level action name (e.g. `"zoom_out"`),
/// not necessarily its display title — good enough for a confirmation
/// dialog; not worth threading the display-title table through for this.
pub fn confirm_overwrite(
    window: &adw::ApplicationWindow,
    other_action_name: &str,
    commit: impl FnOnce() + 'static,
) {
    let dialog = adw::AlertDialog::builder()
        .heading("Shortcut already in use")
        .body(format!(
            "This key combination is already assigned to \u{201c}{other_action_name}\u{201d}. Reassigning it here will remove it from that action."
        ))
        .build();
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("overwrite", "Overwrite");
    dialog.set_response_appearance("overwrite", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");

    dialog.choose(
        Some(window),
        None::<&adw::gio::Cancellable>,
        move |response| {
            if response == "overwrite" {
                commit();
            }
        },
    );
}
