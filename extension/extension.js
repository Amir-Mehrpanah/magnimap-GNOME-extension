import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {getPointerWatcher} from 'resource:///org/gnome/shell/ui/pointerWatcher.js';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as ZoomState from './state.js';
import * as Render from './render.js';

const ACTION_MODE = Shell.ActionMode.NORMAL | Shell.ActionMode.OVERVIEW;
const POINTER_POLL_MS = 1000 / 30;
// How long a look glance holds before sliding back. Each repeated press (key
// held → OS autorepeat, or tapped again) resets this, so holding the key down
// keeps the glance active continuously; letting go lets it time out and snap
// back on its own — no key-release detection needed at all.
const LOOK_HOLD_MS = 350;
const SENSITIVITY_STEP = 0.05;
const DEAD_ZONE_FLASH_SECONDS = 3;

// event, keyed by the GSettings key name. All press-only, no held state.
const SIMPLE_BINDINGS = [
    ['zoom-in', {type: 'ZoomIn'}],
    ['zoom-out', {type: 'ZoomOut'}],
    ['zoom-preset-1', {type: 'ZoomPreset', index: 0}],
    ['zoom-preset-2', {type: 'ZoomPreset', index: 1}],
    ['zoom-preset-3', {type: 'ZoomPreset', index: 2}],
    ['zoom-preset-4', {type: 'ZoomPreset', index: 3}],
    ['zoom-preset-5', {type: 'ZoomPreset', index: 4}],
    ['toggle-minimap', {type: 'ToggleMinimap'}],
    ['snap-minimap-top-left', {type: 'SnapMinimap', corner: ZoomState.Corner.TopLeft}],
    ['snap-minimap-bottom-left', {type: 'SnapMinimap', corner: ZoomState.Corner.BottomLeft}],
    ['snap-minimap-top-right', {type: 'SnapMinimap', corner: ZoomState.Corner.TopRight}],
    ['snap-minimap-bottom-right', {type: 'SnapMinimap', corner: ZoomState.Corner.BottomRight}],
    ['minimap-smaller', {type: 'MinimapSmaller'}],
    ['minimap-bigger', {type: 'MinimapBigger'}],
    ['toggle-extend', {type: 'ToggleExtend'}],
];

const LOOK_BINDINGS = [
    ['look-up', ZoomState.Dir.Up],
    ['look-left', ZoomState.Dir.Left],
    ['look-down', ZoomState.Dir.Down],
    ['look-right', ZoomState.Dir.Right],
];

export default class MagniMapExtension extends Extension {
    enable() {
        const monitor = Main.layoutManager.primaryMonitor;
        this._origin = [monitor.x, monitor.y];

        this._cfg = ZoomState.defaultConfig();
        this._cfg.output = [monitor.width, monitor.height];
        this._state = ZoomState.defaultState();
        this._state.center = [monitor.width / 2, monitor.height / 2];
        this._state.pointer = [...this._state.center];
        this._state.minimap.enabled = true;

        const mainViewport = {
            x: monitor.x,
            y: monitor.y,
            width: monitor.width,
            height: monitor.height,
        };
        this._mainRegion = Main.magnifier.createZoomRegion(
            1, 1, {x: monitor.x, y: monitor.y}, mainViewport);
        // Deliberately NOT Main.magnifier.addZoomRegion(): that would register
        // this region in Main.magnifier's shared _zoomRegions array, which is
        // exactly what native Accessibility Zoom's own on/off toggle (and its
        // Alt+Super+8 shortcut) sweeps through via Main.magnifier.setActive().
        // MagniMap is meant to work fully independently of that toggle in
        // either direction, so it activates its own regions directly instead
        // — see the independent cursor-tracking/unredirect setup below,
        // which replicates the rest of what setActive(true) would have done.
        this._mainRegion.setActive(true);
        this._mainRegion.setClampScrollingAtEdges(false);

        // The minimap region is created/destroyed on demand by
        // _setMinimapPresent(), called from _applyState() below — not here.
        this._minimapRegion = null;

        // Independent of Main.magnifier's own active flag: our own cursor
        // sprite refresh (the shared texture every ZoomRegion's mouse actor
        // clones from — Main.magnifier._updateMouseSprite has no public
        // equivalent, so this is the one deliberately-private call this
        // design needs) and hardware-cursor unredirect, tied to our own
        // enable()/disable() instead of the native toggle's state.
        Meta.disable_unredirect_for_display(global.display);
        this._cursorTracker = Meta.CursorTracker.get_for_display(global.display);
        // Main.magnifier._cursorRoot (holding the shared cursor sprite) has no
        // parent at all until the first ZoomRegion ever activates — whichever
        // one gets there first takes direct ownership of it (not a clone);
        // every later region finds it already parented and correctly clones
        // it instead. If the direct owner (e.g. native zoom's own default
        // region) later deactivates, its _destroyActors() unparents
        // _cursorRoot from the scene graph entirely, orphaning it — our own
        // region's cursor actor, a clone of that now-orphaned source, keeps
        // every property (visible, opacity, size, position) perfectly
        // correct while painting nothing. Make sure it's never left
        // unparented, so no one else's deactivation can pull it out from
        // under us.
        this._ensureCursorRootParented();
        Main.magnifier._updateMouseSprite();
        this._cursorChangedId = this._cursorTracker.connect(
            'cursor-changed', () => Main.magnifier._updateMouseSprite());

        // Overlay actors, added after both ZoomRegions exist so they paint on
        // top. Green = current viewport indicator (always on while minimap
        // is enabled). Blue = temporary dead-zone flash (main + minimap).
        this._indicatorActor = new St.Widget({
            style: 'border: 2px solid #00ff00; background-color: transparent;',
            reactive: false,
        });
        this._indicatorActor.hide();
        global.stage.add_child(this._indicatorActor);

        this._deadZoneMainActor = this._createDeadZoneBox();
        this._deadZoneMinimapActor = this._createDeadZoneBox();
        this._deadZoneLabel = new St.Label({
            style: 'color: #3399ff; font-weight: bold; background-color: rgba(0,0,0,0.6); padding: 2px 4px;',
            reactive: false,
        });
        this._deadZoneLabel.hide();
        global.stage.add_child(this._deadZoneLabel);

        // Native zoom's own toggle still calls Main.magnifier.setActive() on
        // itself, and that method does several things MagniMap can't avoid
        // being affected by even though our regions aren't registered in its
        // _zoomRegions array: it nulls the shared cursor-sprite texture every
        // region's mouse actor clones from, calls showSystemCursor() (which
        // touches the same shared pointer-visibility state our own
        // _updateCursorTracking() manages via hideSystemCursor()), re-enables
        // hardware-cursor unredirect (undoing our own disable, which is what
        // keeps the cursor going through our transform instead of a raw
        // hardware overlay plane), and activating any region (its own
        // default one, on reactivation) re-adds that region's actor as the
        // newest — and therefore topmost-painted — child of global.stage,
        // burying ours. React to all of it without touching native zoom's
        // own state in either direction: just re-run our own logic so it
        // wins over whatever shared state native's transition just changed.
        this._activeChangedId = Main.magnifier.connect('active-changed', () => {
            this._ensureCursorRootParented();
            Meta.disable_unredirect_for_display(global.display);
            Main.magnifier.showSystemCursor();
            Main.magnifier._updateMouseSprite();
            this._updateCursorTracking();
            if (this._mainRegion?._magView)
                global.stage.set_child_above_sibling(this._mainRegion._magView, null);
            if (this._minimapRegion?._magView)
                global.stage.set_child_above_sibling(this._minimapRegion._magView, null);
            this._raiseOverlays();
        });

        this._settings = this.getSettings();
        this._state.sensitivity = this._settings.get_double('sensitivity');
        this._sensitivityChangedId = this._settings.connect('changed::sensitivity', () => {
            this._setSensitivity(this._settings.get_double('sensitivity'));
        });

        this._keybindings = [];
        for (const [key, event] of SIMPLE_BINDINGS) {
            Main.wm.addKeybinding(
                key, this._settings, Meta.KeyBindingFlags.NONE, ACTION_MODE,
                () => this._dispatch(event));
            this._keybindings.push(key);
        }

        Main.wm.addKeybinding(
            'sensitivity-up', this._settings, Meta.KeyBindingFlags.NONE, ACTION_MODE,
            () => this._adjustSensitivity(SENSITIVITY_STEP));
        this._keybindings.push('sensitivity-up');
        Main.wm.addKeybinding(
            'sensitivity-down', this._settings, Meta.KeyBindingFlags.NONE, ACTION_MODE,
            () => this._adjustSensitivity(-SENSITIVITY_STEP));
        this._keybindings.push('sensitivity-down');

        this._lookTimeouts = new Map();
        for (const [key, dir] of LOOK_BINDINGS) {
            Main.wm.addKeybinding(
                key, this._settings, Meta.KeyBindingFlags.NONE, ACTION_MODE,
                () => this._startLook(dir));
            this._keybindings.push(key);
        }

        this._pointerWatch = getPointerWatcher().addWatch(POINTER_POLL_MS, () => {
            const [x, y] = global.get_pointer();
            // ZoomRegion._getMousePosition() (which our own per-region
            // scrollToMousePos() calls, in _updateCursorTracking() below)
            // reads the cursor's on-screen position from Main.magnifier's own
            // xMouse/yMouse properties, not a live pointer read. Those are
            // normally kept fresh by Main.magnifier.scrollToMousePos()'s own
            // tracking loop (which native zoom's toggle starts/stops) — with
            // that loop stopped (native zoom off), they'd otherwise freeze at
            // whatever they last were, making our own cursor clone appear
            // stuck in place rather than actually invisible. Keep them fresh
            // ourselves. (Not calling Main.magnifier.scrollToMousePos(x, y)
            // itself: it forEachs over Main.magnifier's own _zoomRegions,
            // including native's default region, which throws in
            // _updateCloneGeometry() -> this._uiGroupClone.ease(...) when
            // that region is inactive — exactly the shared-loop-exception
            // class of bug fixed earlier tonight, just via a different null.)
            Main.magnifier.xMouse = x;
            Main.magnifier.yMouse = y;

            this._dispatch({
                type: 'PointerAbs',
                pos: [x - this._origin[0], y - this._origin[1]],
            });
            this._updateCursorTracking();
        });

        this._applyState();
    }

    // See enable()'s comment: whichever ZoomRegion activates first takes
    // direct (non-clone) ownership of Main.magnifier._cursorRoot; if that
    // region later deactivates, it unparents _cursorRoot entirely, orphaning
    // the source our own region's cursor actor clones from. Once it has any
    // parent, every future _createActors() call — ours or native's — clones
    // it instead of re-claiming direct ownership, so this only ever needs to
    // act once, but is safe to call repeatedly.
    _ensureCursorRootParented() {
        const cursorRoot = Main.magnifier._cursorRoot;
        if (cursorRoot && !cursorRoot.get_parent())
            global.stage.add_child(cursorRoot);
    }

    _createDeadZoneBox() {
        const actor = new St.Widget({
            style: 'border: 2px solid #3399ff; background-color: rgba(51, 153, 255, 0.15);',
            reactive: false,
        });
        actor.hide();
        global.stage.add_child(actor);
        return actor;
    }

    // Keeps each region's displayed cursor position in sync with the real
    // mouse independently of Main.magnifier's own tracking loop (which only
    // updates regions registered in its shared _zoomRegions array — ours
    // deliberately aren't). Safe to call every tick: with mouseTrackingMode
    // NONE (the default, unchanged for both regions), ZoomRegion.scrollToMousePos()
    // only repositions the cursor/crosshairs actor from the current ROI, it
    // never touches ROI itself — zero conflict with our own setROI() calls.
    _updateCursorTracking() {
        let overAny = false;
        if (this._mainRegion?.scrollToMousePos())
            overAny = true;
        if (this._minimapRegion?.scrollToMousePos())
            overAny = true;
        if (overAny)
            Main.magnifier.hideSystemCursor();
        else
            Main.magnifier.showSystemCursor();
    }

    // Press starts (or extends, if already looking that direction) a timed
    // glance; releasing the physical key just stops the repeat presses that
    // were extending it, and it slides back on its own once the timeout
    // fires. Deliberately avoids needing a real key-release signal at all.
    _startLook(dir) {
        this._dispatch({type: 'Look', dir, pressed: true});

        const existing = this._lookTimeouts.get(dir);
        if (existing)
            GLib.source_remove(existing);

        const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, LOOK_HOLD_MS, () => {
            this._lookTimeouts.delete(dir);
            this._dispatch({type: 'Look', dir, pressed: false});
            return GLib.SOURCE_REMOVE;
        });
        this._lookTimeouts.set(dir, id);
    }

    // Both the hotkeys and the prefs-window slider end up here: hotkeys just
    // write the new value to GSettings, which fires 'changed::sensitivity'
    // (even for changes made by this same process), routing back through
    // _setSensitivity — one single application point either way.
    _adjustSensitivity(delta) {
        const value = Math.min(Math.max(this._state.sensitivity + delta, 0), 1);
        this._settings.set_double('sensitivity', value);
    }

    _setSensitivity(value) {
        this._dispatch({type: 'SetSensitivity', value});
        this._flashDeadZone();
    }

    _flashDeadZone() {
        this._deadZoneSecondsLeft = DEAD_ZONE_FLASH_SECONDS;
        this._updateDeadZoneFlash();

        if (this._deadZoneTimeoutId)
            GLib.source_remove(this._deadZoneTimeoutId);
        this._deadZoneTimeoutId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 1, () => {
            this._deadZoneSecondsLeft--;
            if (this._deadZoneSecondsLeft <= 0) {
                this._deadZoneTimeoutId = null;
                this._deadZoneMainActor.hide();
                this._deadZoneMinimapActor.hide();
                this._deadZoneLabel.hide();
                return GLib.SOURCE_REMOVE;
            }
            this._updateDeadZoneFlash();
            return GLib.SOURCE_CONTINUE;
        });
    }

    _updateDeadZoneFlash() {
        const renderPlan = ZoomState.plan(this._cfg, this._state);
        const dz = ZoomState.deadZone(this._cfg, this._state);

        const mainRect = ZoomState.mapRectThroughPass(renderPlan.main, dz);
        Render.positionRect(this._deadZoneMainActor, mainRect, this._origin);

        this._deadZoneLabel.set_text(`[DEAD ZONE (${this._deadZoneSecondsLeft}s)]`);
        const labelPos = Render.toAbsoluteRect(mainRect, this._origin);
        this._deadZoneLabel.set_position(labelPos.x, labelPos.y);
        this._deadZoneLabel.show();

        if (renderPlan.minimap) {
            const minimapRect = ZoomState.mapRectThroughPass(renderPlan.minimap, dz);
            Render.positionRect(this._deadZoneMinimapActor, minimapRect, this._origin);
        } else {
            this._deadZoneMinimapActor.hide();
        }
    }

    _dispatch(event) {
        this._state = ZoomState.step(this._cfg, this._state, event);
        this._applyState();
    }

    _applyState() {
        const renderPlan = ZoomState.plan(this._cfg, this._state);
        Render.applyMain(this._mainRegion, renderPlan.main, this._origin);

        this._setMinimapPresent(!!renderPlan.minimap);
        if (renderPlan.minimap)
            Render.applyMinimap(this._minimapRegion, renderPlan.minimap, this._origin);
        Render.applyIndicator(this._indicatorActor, renderPlan.indicator, this._origin);
    }

    // Fully creates/destroys the minimap ZoomRegion — never registered via
    // Main.magnifier.addZoomRegion() (see enable()'s comment), so there's no
    // shared array to keep in sync; just activate/deactivate it directly.
    _setMinimapPresent(present) {
        if (present === !!this._minimapRegion)
            return;

        if (present) {
            const dstOut = Render.toAbsoluteRect(
                ZoomState.minimapDst(this._cfg, this._state), this._origin);
            this._minimapRegion = Main.magnifier.createZoomRegion(
                1, 1, {x: this._origin[0], y: this._origin[1]}, dstOut);
            this._minimapRegion.setActive(true);
            this._minimapRegion.setClampScrollingAtEdges(false);
            // A freshly created region's actor is added to global.stage as
            // the newest (topmost) child, burying our overlay actors added
            // once back in enable() — raise them back above it.
            this._raiseOverlays();
        } else {
            this._minimapRegion.setActive(false);
            this._minimapRegion = null;
        }
    }

    _raiseOverlays() {
        for (const actor of [
            this._indicatorActor, this._deadZoneMainActor,
            this._deadZoneMinimapActor, this._deadZoneLabel,
        ])
            global.stage.set_child_above_sibling(actor, null);
    }

    disable() {
        if (this._lookTimeouts) {
            for (const id of this._lookTimeouts.values())
                GLib.source_remove(id);
            this._lookTimeouts = null;
        }

        if (this._deadZoneTimeoutId) {
            GLib.source_remove(this._deadZoneTimeoutId);
            this._deadZoneTimeoutId = null;
        }

        if (this._pointerWatch) {
            this._pointerWatch.remove();
            this._pointerWatch = null;
        }

        if (this._keybindings) {
            for (const key of this._keybindings)
                Main.wm.removeKeybinding(key);
            this._keybindings = null;
        }
        if (this._settings && this._sensitivityChangedId) {
            this._settings.disconnect(this._sensitivityChangedId);
            this._sensitivityChangedId = null;
        }
        this._settings = null;

        if (this._cursorTracker && this._cursorChangedId) {
            this._cursorTracker.disconnect(this._cursorChangedId);
            this._cursorChangedId = null;
        }
        this._cursorTracker = null;
        Meta.enable_unredirect_for_display(global.display);

        if (this._activeChangedId) {
            Main.magnifier.disconnect(this._activeChangedId);
            this._activeChangedId = null;
        }

        for (const actor of [
            this._indicatorActor, this._deadZoneMainActor,
            this._deadZoneMinimapActor, this._deadZoneLabel,
        ]) {
            actor?.destroy();
        }
        this._indicatorActor = null;
        this._deadZoneMainActor = null;
        this._deadZoneMinimapActor = null;
        this._deadZoneLabel = null;

        // Neither region was ever registered via Main.magnifier.addZoomRegion(),
        // so there's no shared array to remove them from — just deactivate.
        this._mainRegion?.setActive(false);
        this._mainRegion = null;
        this._minimapRegion?.setActive(false);
        this._minimapRegion = null;

        this._cfg = null;
        this._state = null;
        this._origin = null;
    }
}
