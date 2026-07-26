import Adw from 'gi://Adw';
import Gdk from 'gi://Gdk';
import Gio from 'gi://Gio';
import Gtk from 'gi://Gtk';
import {ExtensionPreferences} from 'resource:///org/gnome/Shell/Extensions/js/extensions/prefs.js';

const SHORTCUT_ROWS = [
    ['zoom-in', 'Zoom in'],
    ['zoom-out', 'Zoom out'],
    ['zoom-preset-1', 'Zoom preset 1'],
    ['zoom-preset-2', 'Zoom preset 2'],
    ['zoom-preset-3', 'Zoom preset 3'],
    ['zoom-preset-4', 'Zoom preset 4'],
    ['zoom-preset-5', 'Zoom preset 5'],
    ['toggle-minimap', 'Toggle minimap'],
    ['snap-minimap-top-left', 'Snap minimap to top-left corner'],
    ['snap-minimap-bottom-left', 'Snap minimap to bottom-left corner'],
    ['snap-minimap-top-right', 'Snap minimap to top-right corner'],
    ['snap-minimap-bottom-right', 'Snap minimap to bottom-right corner'],
    ['minimap-smaller', 'Shrink minimap'],
    ['minimap-bigger', 'Enlarge minimap'],
    ['toggle-extend', 'Toggle extend domain'],
    ['look-up', 'Look up'],
    ['look-left', 'Look left'],
    ['look-down', 'Look down'],
    ['look-right', 'Look right'],
    ['sensitivity-up', 'Increase dead-zone sensitivity'],
    ['sensitivity-down', 'Decrease dead-zone sensitivity'],
];

export default class MagniMapPreferences extends ExtensionPreferences {
    fillPreferencesWindow(window) {
        const settings = this.getSettings();
        // Only one shortcut row can be capturing input at a time.
        this._listening = null;

        const page = new Adw.PreferencesPage();
        window.add(page);

        const behaviorGroup = new Adw.PreferencesGroup({title: 'Behavior'});
        page.add(behaviorGroup);
        behaviorGroup.add(this._buildSensitivityRow(settings));

        const shortcutsGroup = new Adw.PreferencesGroup({title: 'Keyboard Shortcuts'});
        page.add(shortcutsGroup);
        for (const [key, label] of SHORTCUT_ROWS)
            shortcutsGroup.add(this._buildShortcutRow(window, settings, key, label));
    }

    _buildSensitivityRow(settings) {
        const row = new Adw.SpinRow({
            title: 'Pointer dead-zone sensitivity',
            subtitle: 'Lower = bigger dead zone (the view pans less eagerly as the mouse moves)',
            adjustment: new Gtk.Adjustment({
                lower: 0, upper: 1, step_increment: 0.05, page_increment: 0.1,
            }),
            digits: 2,
        });
        settings.bind('sensitivity', row, 'value', Gio.SettingsBindFlags.DEFAULT);
        return row;
    }

    _buildShortcutRow(window, settings, key, label) {
        const row = new Adw.ActionRow({title: label});

        const accelLabel = new Gtk.ShortcutLabel({disabled_text: 'Unset', valign: Gtk.Align.CENTER});
        const refresh = () => accelLabel.set_accelerator(settings.get_strv(key)[0] ?? '');
        refresh();

        const button = new Gtk.Button({child: accelLabel, valign: Gtk.Align.CENTER});
        button.connect('clicked', () => this._startListening(window, button, accelLabel, settings, key, refresh));
        row.add_suffix(button);
        return row;
    }

    _startListening(window, button, accelLabel, settings, key, refresh) {
        if (this._listening)
            this._stopListening();

        button.set_sensitive(false);
        accelLabel.set_disabled_text('Press a shortcut… (Esc to cancel)');
        accelLabel.set_accelerator('');

        const controller = new Gtk.EventControllerKey();
        controller.connect('key-pressed', (_ctrl, keyval, keycode, state) => {
            if (keyval === Gdk.KEY_Escape) {
                this._stopListening();
                refresh();
                return Gdk.EVENT_STOP;
            }

            let mask = state & Gtk.accelerator_get_default_mod_mask();
            mask &= ~Gdk.ModifierType.LOCK_MASK;

            // Every MagniMap binding uses at least one modifier; reject a bare
            // key press instead of accepting an easily-mistyped shortcut.
            if (mask === 0 || !Gtk.accelerator_valid(keyval, mask))
                return Gdk.EVENT_STOP;

            settings.set_strv(key, [Gtk.accelerator_name_with_keycode(null, keyval, keycode, mask)]);
            refresh();
            this._stopListening();
            return Gdk.EVENT_STOP;
        });
        window.add_controller(controller);

        this._listening = {button, controller, window, accelLabel};
    }

    _stopListening() {
        if (!this._listening)
            return;
        const {button, controller, window, accelLabel} = this._listening;
        window.remove_controller(controller);
        button.set_sensitive(true);
        accelLabel.set_disabled_text('Unset');
        this._listening = null;
    }
}
