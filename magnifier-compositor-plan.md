# Wayland Magnifier Compositor — Implementation Plan

**Audience:** a coding agent. **Style:** each milestone has deliverables, a hard acceptance test, and an explicit out-of-scope list. Do not skip ahead; do not merge milestones.

---

## 0. Decisions already made (do not relitigate)

| Decision | Value | Reason |
|---|---|---|
| Abstraction level | Own Wayland compositor over a scene graph | Frame-capture magnifiers cannot satisfy *render-the-viewport* or *no-mirror-recursion*; both are cycle-in-the-render-graph problems, not bugs. |
| Toolkit | Rust + [Smithay](https://github.com/Smithay/smithay) | Only mainstream compositor toolkit with a usable **software renderer** (pixman) and a headless path → byte-exact tests. wlroots+C is acceptable if the agent has a strong reason; the plan below is toolkit-agnostic except where marked `[smithay]`. |
| Runtime shape | One binary, three backends: `winit` (nested, dev), `headless+pixman` (tests), `udev/DRM` (real session) | Nested-first keeps the dev loop fast and keeps the machine bootable. |
| Core | Pure `no_std`-compatible crate, zero I/O, zero pixels | ~90% of the feature list is geometry and is testable without a GPU. |

**Non-goals for v1:** XWayland, screencast/portal, multi-output, animation/easing, configuration file, accessibility APIs. Single output, single seat, hard-coded keymap.

---

## 1. Formal model

All coordinates are in **desktop space** unless suffixed `_out` (output/framebuffer space).

- Original output $O = [0,W]\times[0,H]$.
- Zoom ratio $K \in (0.2, 1]$; zoom factor is $1/K$.
- Half-extent $h = \tfrac{K}{2}(W,H)$.
- Extension flag $e \in \{0,1\}$; extended domain
  $$O' = \begin{cases} O & e=0\\ O \oplus [-h_1,h_1]\times[-h_2,h_2] & e=1 \end{cases}$$
- Viewport $V(c) = c + [-h_1,h_1]\times[-h_2,h_2]$.
- Admissible centers $C = \{c : V(c) \subseteq O'\}$, i.e.
  $C = [h_1, W-h_1]\times[h_2, H-h_2]$ when $e=0$, and $C = O$ when $e=1$.
  *(The extension toggle is exactly the statement "every point of $O$ is a reachable viewport center." Implement it that way, not as an ad-hoc padding.)*
- Display map $\varphi_c : V(c) \to [0,W]\times[0,H]$, $\varphi_c(x) = (x - c + h)/K$.
- Look offset $\delta$; displayed center $c_d = \pi_C(c+\delta)$.
- Dead zone $D(c) = c + (1-s)\big([-h_1,h_1]\times[-h_2,h_2]\big)$, sensitivity $s\in[0,1]$.
- Pointer update, for pointer position $m$ (desktop space):
  $$c \leftarrow \pi_C\big(c + m - \pi_{D(c)}(m)\big)$$
  $\pi_B$ = componentwise clamp onto box $B$.
- Minimap: scale $\mu = \text{minimap\_px} / |O'|$, drawn in output space at the snap edge; viewport indicator rect $= \mu\,(V(c_d) - \min O')$.

### 1.1 Invariants (these are the test suite)

| # | Invariant |
|---|---|
| I1 | $V(c) \subseteq O'$ after every event. |
| I2 | $\lvert V\rvert = K^2\lvert O\rvert$; $\varphi_c$ is an orientation-preserving similarity with ratio $1/K$. |
| I3 | $m \in D(c) \Rightarrow c$ unchanged (dead-zone idempotence). |
| I4 | Look press then release returns state to the pre-press value. Requires: **the clamp in $c_d$ never writes back to $c$.** |
| I5 | $e: 0\to1\to0$ with the pointer untouched returns $c$ to its original value, unless the $1\to0$ transition must clamp; that clamp must be $\pi_C$ and nothing else. |
| I6 | Overlay set $U$ (minimap, indicator, HUD) is never an element of scene set $S$. The render graph is a DAG. |
| I7 | No intermediate buffer of size $\ge \lvert O\rvert$ px is ever allocated for the magnified pass. |
| I8 | Every hotkey is a total function `State -> State`. No hotkey may fail, block, or perform I/O. |
| I9 | Two look keys held simultaneously compose additively before clamping. |

---

## 2. Repository layout

```
zoomwm/
  crates/
    zoomcore/      # pure geometry + state machine. deps: none (maybe `glam`). #![forbid(unsafe_code)]
    zoomproto/     # IPC wire types (serde). shared by compositor and CLI.
    zoomwm/        # the compositor. smithay, backends, input, render.
    zoomctl/       # CLI: inject events, dump state. used by tests and by you.
    zoomtest/      # test client + coordinate codec + decoder assertions.
  tests/           # integration tests (headless).
```

`zoomcore` must compile and its full test suite must pass with **no** graphics dependency in the dependency tree. Enforce this in CI with `cargo tree -p zoomcore` and a deny-list.

---

## 3. `zoomcore` — the pure core

Write this first, completely, before touching Smithay.

```rust
pub struct Rect { pub min: [f64; 2], pub max: [f64; 2] }   // axis-aligned, min <= max

pub struct Config {
    pub output:        [f64; 2],          // (W, H)
    pub presets:       Vec<f64>,          // K values, sorted desc
    pub k_step:        f64,               // multiplicative, e.g. 2f64.powf(-1.0/4.0)
    pub k_bounds:      (f64, f64),        // (0.2, 1.0], exclusive lower
    pub look_frac:     f64,               // look shift as fraction of half-extent
    pub minimap_frac_bounds: (f64, f64),
    pub minimap_frac_step:   f64,
}

pub struct State {
    pub k: f64,
    pub center: [f64; 2],
    pub look: [f64; 2],                  // derived from held_looks each step
    pub held_looks: EnumSet<Dir>,
    pub sensitivity: f64,                // s
    pub minimap: Option<Minimap>,        // None = disabled
    pub extend: bool,
    pub pointer: [f64; 2],
}

pub struct Minimap { pub snap: Edge, pub frac: f64 }  // frac = long-edge fraction of output

pub enum Event {
    ZoomIn, ZoomOut, ZoomPreset(usize), ZoomSet(f64),
    Look(Dir, bool),                     // bool = pressed
    ToggleMinimap, SnapMinimap(Edge), MinimapBigger, MinimapSmaller,
    ToggleExtend,
    SetSensitivity(f64),
    PointerAbs([f64; 2]), PointerRel([f64; 2]),
    OutputResized([f64; 2]),
}

/// The only mutator. Total, deterministic, no I/O.
pub fn step(cfg: &Config, st: &State, ev: Event) -> State;

/// Derived quantities — pure functions of (cfg, st). No caching in v1.
pub fn half_extent(cfg,&st) -> [f64;2];
pub fn domain(cfg,&st)        -> Rect;   // O'
pub fn admissible(cfg,&st)    -> Rect;   // C
pub fn viewport(cfg,&st)      -> Rect;   // V(c_d), uses the display center
pub fn dead_zone(cfg,&st)     -> Rect;   // D(c), uses the true center
pub fn plan(cfg,&st)          -> RenderPlan;
```

`RenderPlan` is the sole interface to the renderer — the renderer contains **no geometry logic**:

```rust
pub struct RenderPlan {
    /// Pass A: the magnified view. Render scene S with this src rect filling the whole output.
    pub main: Pass,                       // src: Rect (desktop space), dst: full output_out
    /// Pass B: the minimap. Render scene S again, scaled, into dst_out. None if disabled.
    pub minimap: Option<Pass>,            // src: O', dst: Rect in output space
    /// Overlay-only: the green indicator, in output space. Drawn after both passes.
    pub indicator: Option<Rect>,
}
pub struct Pass { pub src: Rect, pub dst_out: Rect }
```

Notes for the agent:
- `step` returns a new `State`; no `&mut self`. This makes replay tests trivial and makes undo/history a free future feature.
- Zoom changes must **preserve the displayed center** where admissible: after `ZoomIn`, apply $c \leftarrow \pi_C(c)$ with the *new* $C$. Never re-center to the screen middle.
- `look` is recomputed from `held_looks` on every event: $\delta = \text{look\_frac}\cdot h \cdot \sum_{d\in \text{held}} \hat{u}_d$. Never accumulate $\delta$ incrementally.
- Floating point: keep `f64` in the core. All invariants are stated over closed sets, so clamping is exact and no epsilon is needed at this layer.

---

## 4. Render pass specification

Let $S$ = client surfaces + cursor. Let $U$ = minimap texture, indicator rect, HUD. **$U \cap S = \emptyset$ is the whole design.**

Per frame:

1. **Pass A (magnified).** Render $S$ directly into the output framebuffer with the transform induced by `plan.main`: translate by $-\min V$, scale by $1/K$. Do not render into an intermediate the size of $O$ and downscale — that violates I7. `[smithay]` compose per-surface `RelocateRenderElement` + `RescaleRenderElement` (+ `CropRenderElement` for surfaces straddling $\partial V$) and hand the resulting element list to the renderer once. Verify these type names against the Smithay version you pin.
2. **Pass B (minimap).** Only if enabled. Render $S$ again, scale $\mu$, into a small offscreen texture (size = `plan.minimap.dst_out` size, typically ≤ 400 px). Two passes over the scene graph, not one capture reused — this is what makes non-recursion structural rather than subtractive.
3. **Overlay.** Blit the minimap texture at `dst_out`; stroke `plan.indicator` (2 px, `#00FF00`); optional 1 px minimap border.

Cursor: include in $S$ so it magnifies. **Disable the hardware cursor plane** on the DRM backend — the display controller composites it at scale 1 and bypasses your transform. This will be the first thing that looks wrong on real hardware.

Damage tracking: v1 renders full frames unconditionally. Add damage only in M8, and only behind a flag that the conformance test can disable.

---

## 5. Input

- **Pointer.** The compositor owns $m$ in desktop space. Relative devices integrate deltas and clamp to $O'$. Absolute devices (tablet/touch) map through $\varphi_{c_d}^{-1}$, not through the raw output rect. Clients receive ordinary surface-local coordinates and never learn that magnification exists.
- **Hotkeys.** Intercept at the seat level before focus dispatch. Fixed prefix (`Super+Alt` recommended — low collision). Every binding maps to exactly one `Event`. Look keys need **press and release**; if the compositor's key handler swallows the press it must also swallow the release, or `held_looks` leaks. Add a test for key-leak on focus change and on VT switch.
- **Suggested default map** (config comes later):

| Key | Event |
|---|---|
| `Super+Alt+=` / `-` | `ZoomIn` / `ZoomOut` |
| `Super+Alt+1..5` | `ZoomPreset(n)` |
| `Super+Alt+M` | `ToggleMinimap` |
| `Super+Alt+H/J/K/L` | `SnapMinimap(Left/Bottom/Top/Right)` |
| `Super+Alt+[` / `]` | `MinimapSmaller` / `MinimapBigger` |
| `Super+Alt+E` | `ToggleExtend` |
| `Super+Alt+Arrow` | `Look(dir, pressed)` |

---

## 6. IPC (`zoomproto` / `zoomctl`)

A Unix socket at `$XDG_RUNTIME_DIR/zoomwm.sock`, newline-delimited JSON, two message kinds:

```
-> {"inject": {"ZoomPreset": 2}}
-> {"query": "state"}
<- {"state": { ...State... , "plan": {...RenderPlan...}}}
```

This exists for three reasons: it makes integration tests keyboard-free and deterministic; it lets you script the magnifier; and it is the natural insertion point for every future feature. Build it in M2, not later.

---

## 7. Testing

### Layer 1 — core properties (`zoomcore`, `proptest`)

Generate random `Config` and random `Vec<Event>` (length 0–200), fold `step`, assert after every step:

- I1 `viewport ⊆ domain`; I2 area and aspect; I3 idempotence (inject `PointerAbs(p)` for `p ∈ D(c)`, assert `c` unchanged); I9 additivity.
- I4 as a round-trip: for any state and any dir, `step(step(st, Look(d,true)), Look(d,false)) == st`.
- Involutions: `ToggleMinimap`², `ToggleExtend`² fix everything except a single admissible clamp on `center` (state the exception precisely; don't weaken the property to "roughly equal").
- Monotonicity: `ZoomIn` strictly decreases `k` until the bound, then is the identity.
- Snap: minimap `dst_out` touches exactly the snapped edge and is inside the output rect.
- Commutation: `indicator == μ · (viewport − min domain)` recomputed independently in the test, not by calling the same helper the implementation uses.

Target: this suite covers every feature in the request except "pixels actually land where the plan says."

### Layer 2 — renderer conformance (one mechanism, many assertions)

Headless backend + pixman software renderer + a synthetic client from `zoomtest` whose surface is a **coordinate-encoding pattern**: pixel $(x,y)$ painted with a colour encoding $x$ and $y$ (12 bits each across 24-bit RGB; reserve one sentinel colour for "not scene"). Read back the framebuffer, decode each pixel, recover the realized map $\hat\varphi$ pointwise, and assert:

1. $\hat\varphi = \varphi_{c_d}$ **exactly**, on the sublattice where $1/K \in \mathbb{N}$ and the output dimensions are divisible by $1/K$ (use $K \in \{1, 1/2, 1/4\}$ with nearest-neighbour filtering). For general $K$, assert $\lVert\hat\varphi - \varphi\rVert_\infty \le 1$ px. Test the exact cases first; only after they pass should the tolerant ones exist.
2. **Non-recursion (I6):** no decoded coordinate inside the minimap's screen rect is a *scene* coordinate that itself lies in the minimap's screen rect region of the previous frame — more simply: the minimap rect decodes to a consistent affine map of scale $\mu$ over all of $O'$, with no discontinuity. Render two consecutive frames and assert the minimap contents are pixel-identical when the scene is static; a mirror artifact makes them differ.
3. Indicator rect is exactly the pixels the plan says (green, no antialiasing in the test path).
4. I7: instrument the renderer's allocation path and assert no buffer $\ge \lvert O\rvert$ is created during a magnified frame.

No OCR. No golden images. No visual review. If an assertion cannot be phrased as arithmetic on decoded coordinates, it does not belong in Layer 2 — push it into Layer 1.

---

## 8. Milestones

**M0 — skeleton.** Workspace, CI (`fmt`, `clippy -D warnings`, `test`), dependency deny-list on `zoomcore`.
*Accept:* CI green on an empty core. *Out of scope:* everything else.

**M1 — `zoomcore` complete.** All of §3, all of §7 Layer 1.
*Accept:* every invariant in §1.1 that does not mention pixels has a passing property test; `cargo tree -p zoomcore` shows no graphics crate.
*Out of scope:* any Smithay code at all. Do not start M2 with M1 red.

**M2 — nested compositor, no magnification.** Smithay + `winit` backend, `xdg_shell`, seat, keyboard/pointer forwarding, one output, `zoomctl` socket exposing state (which does nothing yet).
*Accept:* `foot` or `weston-terminal` runs inside the nested window, receives input, and `zoomctl query state` returns a `RenderPlan` with $K=1$.
*Out of scope:* DRM, minimap, transforms.

**M3 — magnification.** Wire `plan.main` into the render path per §4.1. Fixed $K$ from CLI, no input handling.
*Accept:* Layer 2 conformance test #1 passes at $K \in \{1, 1/2, 1/4\}$ on headless+pixman, byte-exact. I7 assertion in place.
*Out of scope:* minimap, pointer tracking.

**M4 — minimap.** Second pass, snap edges, size hotkeys, indicator.
*Accept:* conformance tests #2 and #3 pass at all four snap positions and three sizes.
*Out of scope:* pointer tracking, look, extension.

**M5 — pointer + dead zone + look.** §5, driven both by real input and by IPC injection.
*Accept:* a scripted `zoomctl` replay of ≥50 events reproduces, pixel-for-pixel, a frame predicted from `zoomcore`'s plan. Key-leak tests pass.
*Out of scope:* extension.

**M6 — extension toggle.** $O'$ with $e=1$; the region outside $O$ renders as a configurable solid colour and is decoded as the sentinel in tests.
*Accept:* with $e=1$, every point of $O$ is reachable as a viewport center via pointer motion alone (property test at Layer 1, replay test at Layer 2); the sentinel region matches the plan exactly.

**M7 — real session.** `udev`/DRM backend, hardware cursor disabled, VT switching, a `zoomwm.desktop` session entry, graceful exit.
*Accept:* boots to the session, runs a terminal and a browser, all hotkeys work, no key leaks across VT switch.
*Out of scope:* XWayland, portals, multi-monitor.

**M8 — hardening (open-ended).** Damage tracking behind a flag, XWayland, screencast portal, multi-output, config file.

---

## 9. Adding a feature later (follow this recipe exactly)

1. Add fields to `State` / variants to `Event`. Extend `step`. **Never** add geometry logic to the renderer.
2. State the new invariant in the §1.1 style *before* implementing, and add its Layer 1 property test.
3. If it produces pixels, it is either a new `Pass` (derived from $S$) or a new overlay element (never in $S$). Extend `RenderPlan`; keep I6 checkable by construction.
4. If it is time-dependent (smoothing, easing, inertia), the signature becomes `step(cfg, st, ev, dt)` with `dt` supplied by the caller. Do not read a clock inside the core, ever — that is the one change that would destroy the replay tests.
5. Add a `zoomctl` injection path so the feature is testable without a keyboard.

---

## 10. Known traps

- Hardware cursor plane bypassing the transform (M7).
- Key-release loss for look keys on focus change / VT switch / grab.
- Smithay API churn: **pin an exact version** and vendor the `anvil` reference compositor for the pinned tag as a reading reference.
- Fractional output scale interacting with $1/K$: force scale 1 in v1 and assert it.
- pixman renderer's filtering must be nearest-neighbour in tests, or the exact assertions become tolerant ones silently.
- Client-side buffer scale and subsurfaces: a surface tree must be transformed as a tree, not per-surface with independently rounded offsets, or seams appear at $\pm1$ px.
