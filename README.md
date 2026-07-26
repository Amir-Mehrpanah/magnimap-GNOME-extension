# MagniMap

A GNOME Shell 46 extension that adds a minimap, dead-zone pointer panning, and an
extend-domain toggle on top of GNOME's own built-in magnifier — instead of building a
separate zoom renderer from scratch, it drives GNOME's real `Main.magnifier`
infrastructure directly and fully coexists with the native Accessibility Zoom feature.

## Features

- **Zoom presets and stepped zoom in/out**, all hotkey-driven.
- **Minimap** showing the whole (optionally extended) desktop scaled down, snapped to
  any screen corner, with a live green rectangle showing exactly what the main view
  currently frames.
- **Pointer dead-zone panning**: the view only pans once the real mouse leaves a
  configurable dead zone around the current center, instead of chasing the pointer
  1:1. Sensitivity is adjustable live (hotkeys or the settings window), with a
  temporary on-screen flash showing the dead zone's current size whenever it changes.
- **Look/glance keys**: tap-and-hold a direction to glance that way; it slides back on
  release.
- **Extend-domain toggle**: lets the viewport center reach every point of the real
  desktop, including areas that would otherwise be unreachable near the screen edges
  at high zoom.
- **Fully independent of GNOME's native Accessibility Zoom** — toggling native zoom on
  or off, from Settings or its own `Alt+Super+8` shortcut, has no effect on MagniMap,
  and vice versa. They can be used separately or side by side.
- **Every shortcut is rebindable** from the built-in settings window.

## Requirements

- GNOME Shell 46
- X11 session (`$XDG_SESSION_TYPE=x11`)

## Installation

### From extensions.gnome.org

Once the listing is live, install/update it like any other extension via the
[GNOME Extensions website](https://extensions.gnome.org) or the Extensions app —
no manual steps needed.

### Manual / development install

```sh
git clone https://github.com/Amir-Mehrpanah/magnimap-GNOME-extension.git
glib-compile-schemas magnimap-GNOME-extension/extension/schemas/
ln -s "$(pwd)/magnimap-GNOME-extension/extension" ~/.local/share/gnome-shell/extensions/magnimap@amir
gnome-extensions enable magnimap@amir
```

The `glib-compile-schemas` step is required for a symlinked/manual install: unlike
`gnome-extensions install` (or extensions.gnome.org), a plain symlink doesn't get its
schema compiled automatically, so `enable()` will fail with a `GLib.FileError` looking
for `schemas/gschemas.compiled` if this step is skipped. Re-run it whenever
`org.gnome.shell.extensions.magnimap.gschema.xml` changes.

Then restart GNOME Shell to pick it up: **Alt+F2 → r → Enter** (X11 sessions only —
this restarts the shell in place, no logout needed).

## Settings

Open the settings window with:

```sh
gnome-extensions prefs magnimap@amir
```

or through a graphical extensions manager (e.g. GNOME's Extension Manager app). It has
a sensitivity slider and a click-to-rebind row for every shortcut below.

## Default shortcuts

All bindings use `Shift+Super+Alt` plus the key shown, chosen to avoid colliding with
GNOME's own default keybindings.

| Key | Action |
|---|---|
| `=` / `-` | Zoom in / out |
| `1`–`5` | Zoom presets |
| `M` | Toggle minimap |
| `H` / `J` / `K` / `L` | Snap minimap to top-left / bottom-left / top-right / bottom-right |
| `[` / `]` | Shrink / enlarge minimap |
| `E` | Toggle extend-domain |
| `W` / `A` / `S` / `D` | Look up / left / down / right (hold) |
| `.` / `,` | Increase / decrease dead-zone sensitivity |

## How it works

MagniMap drives two of GNOME's own `Main.magnifier` `ZoomRegion` instances directly
(one for the main view, one for the minimap) rather than implementing its own scene
renderer, reusing GNOME's tested scaling/clipping/cursor-sprite handling. A small pure
JS module (`state.js`) implements the actual zoom/pan/dead-zone/extend-domain state
machine and geometry as plain, side-effect-free functions, tested independently of the
shell via a standalone property-based test suite (`gjs tests/state.test.js`).