# zoomwm — a GNOME Shell magnifier extension

## What this is

A GNOME Shell extension (pure GJS/JavaScript) that adds the magnifier described in
`magnifier-compositor-plan.md` — formal, invariant-tested geometry; a minimap with a
viewport indicator; a look/pan dead-zone with configurable sensitivity; an "extend"
domain toggle; scriptable hotkeys — as an accessory to the user's real, actual GNOME
desktop, not a separate compositor session.

**Environment this targets:** GNOME Shell 46.0, Ubuntu 24.04.4 LTS, X11 session
(`$XDG_SESSION_TYPE=x11`).

**Everything lives in JS. No Rust, no daemon process, no IPC layer, no separate
compositor, and no custom `Clutter.Clone` renderer either.** The extension drives
GNOME's own built-in `Main.magnifier` singleton directly.

## Background

The first attempt at this magnifier was a standalone Rust + Smithay Wayland compositor
(`magnifier-compositor-plan.md`, M0–M8, three backends, five crates including a whole
separate GTK settings app, ~7000 lines). It was fully reverted in one commit after
hours of trial and error, with zero partial milestone left standing — the failure mode
was too much unverified surface area (toolchain, three backends, IPC, a separate
settings binary) built before anything was ever observably working.

## Why this architecture

- A separate Wayland compositor can never see the user's real desktop windows —
  Wayland gives one compositor zero access to another's surfaces. That's a
  protocol-level wall, not a bug to code around.
- A from-scratch `Clutter.Clone` renderer inside an extension would be one step
  better, but still means reimplementing scene-graph cloning, scaling, and
  cursor-sprite handling that GNOME's own magnifier already does.
- GNOME 46's `Main.magnifier` (instantiated eagerly at shell startup, `js/ui/main.js`)
  is not just a technique to imitate — it's a live, in-process object extensions can
  drive directly: `createZoomRegion(xMag, yMag, roi, viewport)` / `addZoomRegion` /
  `getZoomRegions` / `clearAllZoomRegions`, and each `ZoomRegion` has `setROI` /
  `setViewPort` / `setClampScrollingAtEdges`. Cursor magnification is already handled
  internally (a separate `MouseSpriteContent` actor) — not something this extension
  needs to reimplement.
- A real shipped extension, "Better Desktop Zoom", proves extensions do integrate with
  this magnifier infrastructure (via the `org.gnome.desktop.a11y.magnifier` GSettings
  schema, in its case). That schema is the documented/stable path, but it only
  supports **one** magnifier region and has no minimap concept — so it can't alone
  deliver this spec's minimap. The minimap needs the direct JS API's ability to run a
  **second, independent `ZoomRegion`**.
- Net effect: drive two `Main.magnifier` `ZoomRegion` instances (main view + minimap)
  with ROI/viewport rects computed every step by this extension's own ported state
  machine. This is less code than building a custom renderer, and reuses GNOME's own
  tested rendering (scaling, clipping, cursor sprite) instead of reimplementing it.

## Why this architecture, concretely

`Magnifier.createZoomRegion(xMag, yMag, roi, viewport)` (confirmed from gnome-46
source):
```js
let zoomRegion = new ZoomRegion(this, this._cursorRoot);
zoomRegion.setViewPort(viewPort);
let fixedROI = Object.create(roi);
fixedROI.width = viewPort.width / xMagFactor;
fixedROI.height = viewPort.height / yMagFactor;
zoomRegion.setROI(fixedROI);
zoomRegion.addCrosshairs(this._crossHairs);
return zoomRegion;
```
`roi` and `viewport` are both `{x, y, width, height}` in desktop-pixel coordinates:
`roi` is the source rect (maps directly to this spec's `V(c)`), `viewport` is the
on-screen destination rect (full output for the main view; a small corner rect for the
minimap). Only `roi.x`/`roi.y` survive from the passed-in object — width/height are
always derived from `viewport size / magFactor`, so **after creation, drive the region
by calling `setROI`/`setViewPort` directly each step** (not by re-deriving from
`createZoomRegion` every frame).

Caveats designed around up front, not discovered mid-milestone:
- `setClampScrollingAtEdges(bool)` is real, but it clamps to the literal screen edge —
  it is **not** the same as this spec's `e=1` extended domain `O'` (bounded by `O` plus
  a half-extent box, not unbounded). Set `clamp=false` and do the extension's own
  `π_C` clamping in `state.js`; don't rely on the built-in flag for spec fidelity.
- `Main.magnifier`'s JS API is semi-private (heavy `_`-prefixed internals, no
  documented stability guarantee across shell point releases) — unlike the
  `org.gnome.desktop.a11y.magnifier` GSettings schema. Accepted consciously: it's far
  smaller surface than the reverted Rust attempt, and pinned to a single,
  already-installed GNOME Shell 46.0 on this machine, not a moving target.
- I7 ("no intermediate buffer ≥ |O| px") is no longer independently verifiable once
  rendering is delegated to `Main.magnifier` — dropped as a *tested* invariant (GNOME's
  own renderer is out of this project's control and is already production code); keep
  I1–I6, I8, I9 as tested invariants in `state.js`.
- Whether a `ZoomRegion`'s `viewport` can be positioned/sized arbitrarily in a screen
  corner (needed for the minimap) gets confirmed directly in milestone 2, before
  anything is built on top of the assumption.

## What's reused vs. new

- **Reused directly (not just as a technique)**: two `Main.magnifier` `ZoomRegion`
  instances, one full-screen for the main view, one small/snap-positioned for the
  minimap. GNOME's own code does all actor/clone/scale/cursor work.
- **New, in JS**: a direct port of `magnifier-compositor-plan.md` §3's pure functions
  (`step`, `plan`, `admissible`, `dead_zone`, `viewport`, `domain`, `half_extent`) and
  the invariants that still apply (I1–I6, I8, I9) as tests. These functions produce
  ROI/viewport rects, dead-zone math, and extend-domain clamping; the only new thing
  versus the Rust core is that their output gets handed to `ZoomRegion.setROI`/
  `setViewPort` instead of to a custom renderer. The green viewport indicator overlay
  on the minimap is new, custom-drawn (a plain `St.Widget` with a CSS border) — GNOME's
  crosshairs are a different, unrelated widget.

## Structure

```
extension/
  metadata.json    # uuid, name, description, shell-version: ["46"]
  extension.js     # enable(): create 2 ZoomRegions via Main.magnifier, register
                    # hotkeys, wire input -> state.js -> render.js every step
                    # disable(): clearAllZoomRegions() and remove keybindings —
                    # cleanup here matters more than in a typical extension, since a
                    # ZoomRegion left registered after a bad reload leaves the real
                    # desktop stuck zoomed
  state.js         # port of zoomcore: Config, State, Event, step(), plan(),
                    # admissible(), dead_zone(), viewport(), domain(), half_extent().
                    # Zero `gi://` imports — must run standalone via plain `gjs`.
  render.js        # takes plan()'s RenderPlan, calls setROI/setViewPort/setMagFactor
                    # on both ZoomRegions, positions the custom indicator overlay
  schemas/
    org.gnome.shell.extensions.zoomwm.gschema.xml   # keybinding + settings keys;
                    # Main.wm.addKeybinding requires a real Gio.Settings object backed
                    # by a compiled schema — there is no path that skips this
  prefs.js         # (later) Adw-based settings UI, separate GTK4 process, shares
                    # state with extension.js only via GSettings
tests/
  state.test.js    # invariant tests, run via plain `gjs tests/state.test.js`
```

## Milestones (ordered for fastest possible observable feedback first)

1. **Skeleton**: extension loads via `gnome-extensions enable`; `Alt+F2 → r → Enter`
   picks up edits. *Accept: shell restarts cleanly and `gnome-extensions info` shows
   it enabled.* Confirms the dev loop before anything else.
2. **Drive one hardcoded `ZoomRegion`**: `enable()` calls
   `Main.magnifier.createZoomRegion(2, 2, {x:0,y:0}, fullScreenRect)`,
   `Main.magnifier.addZoomRegion(...)`; `disable()` calls `clearAllZoomRegions()`.
   *Accept: the real desktop visibly zooms 2× on enable, un-zooms cleanly on disable,
   no leftover zoomed state survives a shell restart.* This is the milestone that
   validates the whole "drive Main.magnifier" bet, in isolation, before any of this
   extension's own state machine exists.
   - **Also test here**: create a second small `ZoomRegion` with a corner-sized
     `viewport` (e.g. 300×200 at bottom-right) to confirm arbitrary positioning works
     before milestone 5 depends on it.
3. **State machine**: `state.js` ported, invariant tests (I1–I6, I8, I9) passing via
   plain `gjs tests/state.test.js` — no shell, no `Main.magnifier` involved yet.
4. **Wire state → main `ZoomRegion`**: `plan().main`'s ROI/viewport drive the region
   from milestone 2 every step (on a timer or input event, not per-compositor-frame
   since there's no compositor here). *Accept: zoom presets and pan reproduce
   `φ_c(x) = (x - min(V))/K` on the real desktop.*
5. **Minimap**: second `ZoomRegion` + custom indicator overlay per
   `plan().minimap`/`indicator`. *Accept: minimap shows the extended domain scaled
   down; indicator rect tracks the main view; verify by inspection that the minimap
   never shows itself (I6) — trivially true here since it's a structurally separate
   `ZoomRegion`, not a clone-of-a-clone.*
6. **Pointer + dead zone + look keys + hotkeys**: full input wiring per spec §5, using
   the `schemas/` + `addKeybinding` mechanism from the start (not deferred — it's a
   required build step, confirmed via `tiling-assistant`/`appindicator` on this
   machine: `glib-compile-schemas schemas/`, looked up automatically by the
   `Extension` base class's `this.getSettings()`).
7. **Extend-domain toggle**: implemented via `state.js`'s own `O'`/`π_C` math (set
   `ZoomRegion.setClampScrollingAtEdges(false)` once and let the extension's own clamp
   do the real work — see caveat above).

## Resolved decisions

- **Test framework**: no `jasmine-gjs` or equivalent is installed on this machine
  (confirmed: only bare `gjs 1.80.2`). No dependency added — a small hand-rolled
  property-test loop in plain GJS (a seeded PRNG + a few hundred random `Event`
  sequences folded through `step()`, asserting invariants after each step, mirroring
  the old spec's proptest approach without needing the crate).
- **Hotkey registration**: requires a compiled `schemas/*.gschema.xml` — confirmed
  mandatory, not just a naming/collision question. Collision-checked against
  `org.gnome.desktop.wm.keybindings` before picking exact bindings, same
  `Super+Alt+...` prefix as the old spec suggested.
- **Extension UUID**: `zoomwm@amir`, installed at
  `~/.local/share/gnome-shell/extensions/zoomwm@amir/`.

## Testing/iteration loop

No nested test mode available (`gnome-shell --nested --wayland` needs a Wayland host
session; this machine's session is X11). Iteration is: edit → `Alt+F2 → r → Enter`
(restarts the shell in place, same X11 session, no logout) → observe. Recovery:
disable or delete the extension directory from a plain-text VT — use Ctrl+Alt+F3 or
higher on this machine, not F1/F2 (both are GDM-graphical and just reattach to the
existing desktop session rather than giving a genuinely separate one).

## Verification

- Milestone 3's invariant tests: `gjs tests/state.test.js` exits 0.
- Milestones 2, 4–7: manual verification in the live X11 session (edit → restart shell
  → observe), since there's no headless test path once rendering is delegated to
  `Main.magnifier` — an accepted, explicit tradeoff versus the old plan's
  pixel-decoding Layer 2, not an oversight.
