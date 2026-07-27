// Pure geometry/state-machine core. Zero `gi://` imports — must run standalone
// via plain `gjs`, no shell involved. Direct port of the Rust `zoomcore` crate
// (magnifier-compositor-plan.md §3), driving Main.magnifier's ZoomRegion API
// instead of a custom renderer (see render.js).

// ---- geometry ----

export function rectWidth(r) {
    return r.max[0] - r.min[0];
}

export function rectHeight(r) {
    return r.max[1] - r.min[1];
}

export function rectArea(r) {
    return rectWidth(r) * rectHeight(r);
}

export function rectContains(r, p) {
    return p[0] >= r.min[0] && p[0] <= r.max[0] &&
           p[1] >= r.min[1] && p[1] <= r.max[1];
}

export function add(a, b) {
    return [a[0] + b[0], a[1] + b[1]];
}

export function sub(a, b) {
    return [a[0] - b[0], a[1] - b[1]];
}

export function scale(a, s) {
    return [a[0] * s, a[1] * s];
}

/** Componentwise clamp of p onto rect r (`π_B` in the spec). */
export function clampPoint(p, r) {
    return [
        Math.min(Math.max(p[0], r.min[0]), r.max[0]),
        Math.min(Math.max(p[1], r.min[1]), r.max[1]),
    ];
}

function clampScalar(v, bounds) {
    return Math.min(Math.max(v, bounds[0]), bounds[1]);
}

// ---- directions / corners ----

export const Dir = Object.freeze({Left: 'left', Right: 'right', Up: 'up', Down: 'down'});
export const Corner = Object.freeze({
    TopLeft: 'top-left', TopRight: 'top-right',
    BottomLeft: 'bottom-left', BottomRight: 'bottom-right',
});

// Desktop space is y-down, so Up/Down are negative/positive y respectively.
const DIR_UNIT = {
    [Dir.Left]: [-1, 0],
    [Dir.Right]: [1, 0],
    [Dir.Up]: [0, -1],
    [Dir.Down]: [0, 1],
};

export function dirUnit(dir) {
    return DIR_UNIT[dir];
}

// ---- config ----

export function defaultConfig() {
    return {
        output: [1920.0, 1080.0],
        // 5 entries so the default keymap's Super+Alt+1..5 all bind to a real
        // preset; evenly log-spaced from 1.0 down to 0.25.
        presets: [1.0, Math.SQRT1_2, 0.5, 0.5 * Math.SQRT1_2, 0.25],
        kStep: Math.pow(2, -0.25),
        kBounds: [0.2, 1.0],
        lookFrac: 0.5,
        minimapFracBounds: [0.1, 0.3],
        minimapFracStep: 0.01,
    };
}

// ---- state ----

export function defaultMinimap() {
    return {enabled: false, snap: Corner.BottomRight, frac: 0.2};
}

export function defaultState() {
    return {
        k: 1.0,
        center: [960.0, 540.0],
        // Derived from heldLooks on every step() call; never accumulated.
        look: [0.0, 0.0],
        heldLooks: new Set(),
        sensitivity: 1.0,
        minimap: defaultMinimap(),
        extend: false,
        pointer: [960.0, 540.0],
    };
}

function cloneState(st) {
    return {
        ...st,
        center: [...st.center],
        look: [...st.look],
        heldLooks: new Set(st.heldLooks),
        minimap: {...st.minimap},
        pointer: [...st.pointer],
    };
}

export function statesEqual(a, b) {
    return a.k === b.k &&
        a.center[0] === b.center[0] && a.center[1] === b.center[1] &&
        a.look[0] === b.look[0] && a.look[1] === b.look[1] &&
        a.sensitivity === b.sensitivity &&
        a.extend === b.extend &&
        a.pointer[0] === b.pointer[0] && a.pointer[1] === b.pointer[1] &&
        a.minimap.enabled === b.minimap.enabled &&
        a.minimap.snap === b.minimap.snap &&
        a.minimap.frac === b.minimap.frac &&
        a.heldLooks.size === b.heldLooks.size &&
        [...a.heldLooks].every(d => b.heldLooks.has(d));
}

// ---- derived quantities (pure functions of cfg, st; no caching) ----

export function halfExtent(cfg, st) {
    return [st.k * cfg.output[0] / 2.0, st.k * cfg.output[1] / 2.0];
}

/** The extended domain O'. */
export function domain(cfg, st) {
    const [w, h] = cfg.output;
    if (st.extend) {
        const he = halfExtent(cfg, st);
        return {min: [-he[0], -he[1]], max: [w + he[0], h + he[1]]};
    }
    return {min: [0.0, 0.0], max: [w, h]};
}

/**
 * The admissible set C of viewport centers.
 *
 * When extend is true this deliberately returns the *un-extended* O, not O'
 * — this looks like it should be O' but isn't: for any c in O,
 * V(c) = c + [-h,h] ⊆ O + [-h,h] = O' by construction, which is exactly
 * invariant I1. Returning O' here would let c roam past O and break that
 * containment.
 */
export function admissible(cfg, st) {
    const [w, h] = cfg.output;
    if (st.extend) {
        return {min: [0.0, 0.0], max: [w, h]};
    }
    const he = halfExtent(cfg, st);
    return {min: [he[0], he[1]], max: [w - he[0], h - he[1]]};
}

/** The real, un-extended screen rect — always [0,0] to cfg.output. */
export function screenRect(cfg) {
    return {min: [0.0, 0.0], max: [...cfg.output]};
}

/** V(c_d): the viewport around the displayed (look-shifted, clamped) center. */
export function viewport(cfg, st) {
    const he = halfExtent(cfg, st);
    const cd = clampPoint(add(st.center, st.look), admissible(cfg, st));
    return {min: sub(cd, he), max: add(cd, he)};
}

/** D(c): the dead zone around the *true* center (not c_d). */
export function deadZone(cfg, st) {
    const he = halfExtent(cfg, st);
    const shrunk = scale(he, 1.0 - st.sensitivity);
    return {min: sub(st.center, shrunk), max: add(st.center, shrunk)};
}

// ---- minimap ----

/**
 * Minimap pixel size, aspect-preserving: frac is a fraction of the real
 * screen's long edge, applied to the real screen's long edge — independent
 * of `extend`, so the minimap's own footprint never changes with it.
 */
export function minimapSize(cfg, st) {
    const d = screenRect(cfg);
    const dw = rectWidth(d);
    const dh = rectHeight(d);
    const longEdge = Math.max(cfg.output[0], cfg.output[1]);
    const px = st.minimap.frac * longEdge;
    if (dw >= dh)
        return [px, dh * px / dw];
    return [dw * px / dh, px];
}

/**
 * Where the minimap is drawn, in output space. Touches exactly the snapped
 * corner (both of its edges), not centered along either axis.
 */
export function minimapDst(cfg, st) {
    const [mw, mh] = minimapSize(cfg, st);
    const [w, h] = cfg.output;
    switch (st.minimap.snap) {
    case Corner.TopLeft:
        return {min: [0.0, 0.0], max: [mw, mh]};
    case Corner.TopRight:
        return {min: [w - mw, 0.0], max: [w, mh]};
    case Corner.BottomLeft:
        return {min: [0.0, h - mh], max: [mw, h]};
    case Corner.BottomRight:
        return {min: [w - mw, h - mh], max: [w, h]};
    default:
        throw new Error(`unknown snap corner: ${st.minimap.snap}`);
    }
}

/** Scale factor from real screen space to minimap-texture space. */
export function mu(cfg, st) {
    const [mw] = minimapSize(cfg, st);
    return mw / rectWidth(screenRect(cfg));
}

/**
 * Whether the minimap actually renders: the user has it toggled on, AND
 * the view is actually zoomed in. At k = kBounds[1] (no magnification) the
 * main view already shows everything there is to see, so an overview of it
 * would show nothing new — auto-hide rather than toggle the user's own
 * on/off preference (`minimap.enabled` is left untouched, so zooming back in
 * brings the minimap right back without the user having to press M again).
 */
export function minimapVisible(cfg, st) {
    return st.minimap.enabled && st.k < cfg.kBounds[1];
}

/**
 * The green viewport-indicator rect, in absolute output space:
 * `dst.min + mu * (V(c_d) - min(screen))`, clamped to the minimap's own `dst`
 * box. null if the minimap isn't visible (see minimapVisible). When `extend`
 * lets the viewport reach past the real screen edge, the unclamped rect would
 * fall outside the minimap widget — clamp it to `dst` so it always draws
 * within the minimap's boundaries instead of spilling past them.
 */
export function indicator(cfg, st) {
    if (!minimapVisible(cfg, st))
        return null;
    const d = screenRect(cfg);
    const v = viewport(cfg, st);
    const m = mu(cfg, st);
    const dst = minimapDst(cfg, st);
    const min = [dst.min[0] + (v.min[0] - d.min[0]) * m, dst.min[1] + (v.min[1] - d.min[1]) * m];
    const max = [dst.min[0] + (v.max[0] - d.min[0]) * m, dst.min[1] + (v.max[1] - d.min[1]) * m];
    return {min: clampPoint(min, dst), max: clampPoint(max, dst)};
}

/**
 * Maps a desktop-space rect through a Pass's src -> dstOut similarity
 * transform (the same map plan().main/minimap apply to the scene). Used to
 * project a desktop-space rect, like the dead zone, onto where it actually
 * lands on screen once a Pass's zoom is applied.
 */
export function mapRectThroughPass(pass, rect) {
    const scaleX = rectWidth(pass.dstOut) / rectWidth(pass.src);
    const scaleY = rectHeight(pass.dstOut) / rectHeight(pass.src);
    return {
        min: [
            pass.dstOut.min[0] + (rect.min[0] - pass.src.min[0]) * scaleX,
            pass.dstOut.min[1] + (rect.min[1] - pass.src.min[1]) * scaleY,
        ],
        max: [
            pass.dstOut.min[0] + (rect.max[0] - pass.src.min[0]) * scaleX,
            pass.dstOut.min[1] + (rect.max[1] - pass.src.min[1]) * scaleY,
        ],
    };
}

// ---- plan: the sole interface to render.js — no geometry logic there ----

export function plan(cfg, st) {
    const main = {
        src: viewport(cfg, st),
        dstOut: {min: [0.0, 0.0], max: [...cfg.output]},
    };
    const minimapPass = minimapVisible(cfg, st)
        ? {src: screenRect(cfg), dstOut: minimapDst(cfg, st)}
        : null;
    return {main, minimap: minimapPass, indicator: indicator(cfg, st)};
}

// ---- step: the only mutator ----

/**
 * The only mutator. Total, deterministic, no I/O, never throws on well-typed
 * input.
 *
 * Ends with universal post-passes applied regardless of which event fired:
 * `look` is always freshly derived from `heldLooks` (never accumulated),
 * then `pointer` and `center` are re-clamped into the (possibly
 * just-changed) domain/admissible sets, and `k`/`minimap.frac` are
 * re-clamped against cfg's current bounds. This is what makes I1, I4, and
 * the ToggleMinimap/ToggleExtend involutions hold by construction rather
 * than by per-event special-casing.
 */
export function step(cfg, st, ev) {
    const next = cloneState(st);

    switch (ev.type) {
    case 'ZoomIn':
        next.k = clampScalar(st.k * cfg.kStep, cfg.kBounds);
        break;
    case 'ZoomOut':
        next.k = clampScalar(st.k / cfg.kStep, cfg.kBounds);
        break;
    case 'ZoomPreset': {
        // Out-of-range index leaves k unchanged: step must stay total (I8).
        const k = cfg.presets[ev.index];
        if (k !== undefined)
            next.k = clampScalar(k, cfg.kBounds);
        break;
    }
    case 'ZoomSet':
        // Non-finite input leaves k unchanged: defensive against NaN/Infinity.
        if (Number.isFinite(ev.value))
            next.k = clampScalar(ev.value, cfg.kBounds);
        break;
    case 'Look':
        // Only heldLooks changes here; center is never written directly by a
        // look press/release. This is why I4's round-trip holds.
        if (ev.pressed)
            next.heldLooks.add(ev.dir);
        else
            next.heldLooks.delete(ev.dir);
        break;
    case 'ToggleMinimap':
        next.minimap.enabled = !st.minimap.enabled;
        break;
    case 'SnapMinimap':
        next.minimap.snap = ev.corner;
        break;
    case 'MinimapBigger':
        next.minimap.frac = clampScalar(
            st.minimap.frac + cfg.minimapFracStep, cfg.minimapFracBounds);
        break;
    case 'MinimapSmaller':
        next.minimap.frac = clampScalar(
            st.minimap.frac - cfg.minimapFracStep, cfg.minimapFracBounds);
        break;
    case 'ToggleExtend':
        next.extend = !st.extend;
        break;
    case 'SetSensitivity':
        if (Number.isFinite(ev.value))
            next.sensitivity = clampScalar(ev.value, [0.0, 1.0]);
        break;
    case 'PointerAbs':
        applyPointer(cfg, st, next, ev.pos);
        break;
    case 'PointerRel':
        applyPointer(cfg, st, next, add(st.pointer, ev.delta));
        break;
    case 'OutputResized':
        // cfg.output is immutable input to step, not part of State. The
        // caller updates its own cfg.output before calling step again; this
        // event's only effect here is to fall through to the universal
        // reclamp below, evaluated against the already-updated cfg.
        break;
    default:
        throw new Error(`unknown event type: ${ev.type}`);
    }

    next.look = recomputeLook(cfg, next);
    next.pointer = clampPoint(next.pointer, domain(cfg, next));
    next.center = clampPoint(next.center, admissible(cfg, next));
    // I1b: k and minimap.frac always sit inside cfg's current bounds, even
    // when cfg itself just changed underneath them (e.g. a live config
    // reload that shrinks kBounds/minimapFracBounds below a currently active
    // value) — not just when their own event arm fires.
    next.k = clampScalar(next.k, cfg.kBounds);
    next.minimap.frac = clampScalar(next.minimap.frac, cfg.minimapFracBounds);

    return next;
}

/**
 * Force-releases every currently held look direction — equivalent to
 * synthesizing Look(dir, false) for each dir in heldLooks. Use when a
 * physical key-up cannot be trusted to arrive (keyboard focus change, VT
 * switch) so heldLooks never leaks — see magnifier-compositor-plan.md §5's
 * key-leak note.
 */
export function releaseAllLooks(cfg, st) {
    let acc = st;
    for (const dir of [...st.heldLooks])
        acc = step(cfg, acc, {type: 'Look', dir, pressed: false});
    return acc;
}

function recomputeLook(cfg, st) {
    const he = halfExtent(cfg, st);
    const dirSum = [0.0, 0.0];
    for (const dir of st.heldLooks) {
        const u = dirUnit(dir);
        dirSum[0] += u[0];
        dirSum[1] += u[1];
    }
    return [cfg.lookFrac * he[0] * dirSum[0], cfg.lookFrac * he[1] * dirSum[1]];
}

/** `c <- π_C(c + m - π_{D(c)}(m))`, using the *old* (pre-event) center for D(c). */
function applyPointer(cfg, st, next, p) {
    const m = clampPoint(p, domain(cfg, st));
    const clampedM = clampPoint(m, deadZone(cfg, st));
    next.pointer = m;
    next.center = clampPoint(add(st.center, sub(m, clampedM)), admissible(cfg, next));
}
