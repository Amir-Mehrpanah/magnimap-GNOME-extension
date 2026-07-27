#!/usr/bin/env -S gjs -m
// Run with: gjs tests/state.test.js
// No shell, no `gi://` imports — exercises extension/state.js standalone.

import {
    Corner, Dir, add, admissible, clampPoint, deadZone, defaultConfig,
    dirUnit, domain, halfExtent, indicator, mapRectThroughPass, minimapDst,
    minimapSize, minimapVisible, mu, plan, rectArea, rectWidth, rectHeight,
    releaseAllLooks, screenRect, statesEqual, step, viewport, defaultState,
} from '../extension/state.js';

let passed = 0;
let failed = 0;
const failures = [];

function record(ok, msg) {
    if (ok) {
        passed++;
    } else {
        failed++;
        failures.push(msg);
        print(`FAIL: ${msg}`);
    }
}

function assertEqual(actual, expected, msg) {
    record(actual === expected, `${msg}: expected ${expected}, got ${actual}`);
}

function assertClose(actual, expected, msg, eps = 1e-9) {
    record(Math.abs(actual - expected) <= eps, `${msg}: expected ~${expected}, got ${actual}`);
}

function assertArrayClose(actual, expected, msg, eps = 1e-9) {
    const ok = actual.length === expected.length &&
        actual.every((v, i) => Math.abs(v - expected[i]) <= eps);
    record(ok, `${msg}: expected [${expected}], got [${actual}]`);
}

function assertTrue(cond, msg) {
    record(!!cond, msg);
}

function assertStatesEqual(a, b, msg) {
    record(statesEqual(a, b), `${msg}: states differ`);
}

function cfgWith(overrides) {
    return {...defaultConfig(), ...overrides};
}

function stateWith(overrides) {
    return {...defaultState(), ...overrides, minimap: {...defaultState().minimap, ...(overrides.minimap ?? {})}};
}

// ==== geom ====

{
    const r = {min: [0.0, 0.0], max: [10.0, 10.0]};
    assertArrayClose(clampPoint([5.0, 5.0], r), [5.0, 5.0], 'clamp inside is identity');
    assertArrayClose(clampPoint([-5.0, 20.0], r), [0.0, 10.0], 'clamp outside snaps to boundary');
    const degenerate = {min: [3.0, 3.0], max: [3.0, 3.0]};
    assertArrayClose(clampPoint([0.0, 100.0], degenerate), [3.0, 3.0], 'degenerate rect clamps to point');

    const r2 = {min: [1.0, 2.0], max: [4.0, 6.0]};
    assertClose(rectWidth(r2), 3.0, 'rect width');
    assertClose(rectHeight(r2), 4.0, 'rect height');
    assertClose(rectArea(r2), 12.0, 'rect area');
}

// ==== dir ====

{
    assertArrayClose(dirUnit(Dir.Left), [-1.0, 0.0], 'dir left unit');
    assertArrayClose(dirUnit(Dir.Right), [1.0, 0.0], 'dir right unit');
    assertArrayClose(dirUnit(Dir.Up), [0.0, -1.0], 'dir up unit');
    assertArrayClose(dirUnit(Dir.Down), [0.0, 1.0], 'dir down unit');
}

// ==== config ====

{
    const cfg = defaultConfig();
    assertTrue(cfg.output[0] > 0.0 && cfg.output[1] > 0.0, 'default output positive');
    assertTrue(cfg.kBounds[0] > 0.0 && cfg.kBounds[0] <= cfg.kBounds[1] && cfg.kBounds[1] <= 1.0,
        'default k bounds sane');
    assertTrue(cfg.kStep > 0.0 && cfg.kStep < 1.0, 'default k step in (0,1)');
    assertEqual(cfg.presets.length, 5, 'default keymap binds 5 preset keys');
    for (const k of cfg.presets)
        assertTrue(k >= cfg.kBounds[0] && k <= cfg.kBounds[1], `preset ${k} within k bounds`);
}

// ==== derive ====

{
    const cfg = cfgWith({output: [1000.0, 800.0]});

    assertArrayClose(halfExtent(cfg, stateWith({k: 0.5, center: [500.0, 400.0]})),
        [250.0, 200.0], 'half extent scales with k');

    {
        const d = domain(cfg, stateWith({k: 0.5, center: [500.0, 400.0], extend: false}));
        assertArrayClose(d.min, [0.0, 0.0], 'domain unextended min');
        assertArrayClose(d.max, [1000.0, 800.0], 'domain unextended max');
    }
    {
        const d = domain(cfg, stateWith({k: 0.5, center: [500.0, 400.0], extend: true}));
        assertArrayClose(d.min, [-250.0, -200.0], 'domain extended min');
        assertArrayClose(d.max, [1250.0, 1000.0], 'domain extended max');
    }
    {
        const a = admissible(cfg, stateWith({k: 0.5, center: [500.0, 400.0], extend: true}));
        assertArrayClose(a.min, [0.0, 0.0], 'admissible extended is unextended output min');
        assertArrayClose(a.max, [1000.0, 800.0], 'admissible extended is unextended output max');
    }
    {
        const base = stateWith({k: 0.5, center: [0.0, 0.0], extend: false});
        const st = stateWith({k: 0.5, center: admissible(cfg, base).max, extend: false});
        const v = viewport(cfg, st);
        const d = domain(cfg, st);
        assertTrue(v.min[0] >= d.min[0] && v.min[1] >= d.min[1] &&
            v.max[0] <= d.max[0] && v.max[1] <= d.max[1],
        'viewport subseteq domain for admissible center');
    }
    {
        const st = stateWith({k: 0.5, center: [500.0, 400.0], sensitivity: 1.0, look: [100.0, 0.0]});
        const dz = deadZone(cfg, st);
        assertArrayClose(dz.min, [500.0, 400.0], 'dead zone uses true center not look-shifted (min)');
        assertArrayClose(dz.max, [500.0, 400.0], 'dead zone uses true center not look-shifted (max)');
    }
}

// ==== minimap ====

{
    const cfg = cfgWith({output: [1000.0, 800.0]});

    for (const [corner, checkFn] of [
        [Corner.TopLeft, dst => {
            assertClose(dst.min[0], 0.0, 'snap top-left touches left edge');
            assertClose(dst.min[1], 0.0, 'snap top-left touches top edge');
        }],
        [Corner.TopRight, dst => {
            assertClose(dst.max[0], cfg.output[0], 'snap top-right touches right edge');
            assertClose(dst.min[1], 0.0, 'snap top-right touches top edge');
        }],
        [Corner.BottomLeft, dst => {
            assertClose(dst.min[0], 0.0, 'snap bottom-left touches left edge');
            assertClose(dst.max[1], cfg.output[1], 'snap bottom-left touches bottom edge');
        }],
        [Corner.BottomRight, dst => {
            assertClose(dst.max[0], cfg.output[0], 'snap bottom-right touches right edge');
            assertClose(dst.max[1], cfg.output[1], 'snap bottom-right touches bottom edge');
        }],
    ]) {
        const st = stateWith({minimap: {enabled: true, snap: corner, frac: 0.2}});
        checkFn(minimapDst(cfg, st));
    }

    assertTrue(indicator(cfg, stateWith({minimap: {enabled: false, snap: Corner.BottomRight, frac: 0.2}})) === null,
        'indicator null when disabled');
    assertTrue(
        indicator(cfg, stateWith({k: 0.5, minimap: {enabled: true, snap: Corner.BottomRight, frac: 0.2}})) !== null,
        'indicator non-null when enabled and zoomed in');

    // Auto-hide at k = kBounds[1] (no magnification): the user's own on/off
    // preference (minimap.enabled) is untouched, only the effective
    // visibility and the resulting indicator/plan output are affected.
    const zoomedOutEnabled = stateWith({k: cfg.kBounds[1], minimap: {enabled: true, snap: Corner.BottomRight, frac: 0.2}});
    assertTrue(!minimapVisible(cfg, zoomedOutEnabled), 'minimap auto-hides at k = kBounds[1] even if enabled');
    assertTrue(indicator(cfg, zoomedOutEnabled) === null, 'indicator null at k = kBounds[1] even if enabled');
    assertTrue(zoomedOutEnabled.minimap.enabled, 'auto-hide leaves the user\'s enabled preference untouched');

    const zoomedInEnabled = stateWith({k: 0.5, minimap: {enabled: true, snap: Corner.BottomRight, frac: 0.2}});
    assertTrue(minimapVisible(cfg, zoomedInEnabled), 'minimap reappears once zoomed back in, no re-toggle needed');

    // The minimap always crops the real screen 1:1 — extend must not change
    // its size, scale, or rendered content.
    const notExtended = stateWith({k: 0.5, extend: false, minimap: {enabled: true, snap: Corner.BottomRight, frac: 0.2}});
    const extended = stateWith({k: 0.5, extend: true, minimap: {enabled: true, snap: Corner.BottomRight, frac: 0.2}});

    assertArrayClose(minimapSize(cfg, notExtended), minimapSize(cfg, extended),
        'minimap size unaffected by extend');
    assertClose(mu(cfg, notExtended), mu(cfg, extended), 'minimap scale factor unaffected by extend');

    const screen = screenRect(cfg);
    assertArrayClose(plan(cfg, notExtended).minimap.src.min, screen.min, 'minimap src min is real screen, not extended domain (unextended)');
    assertArrayClose(plan(cfg, notExtended).minimap.src.max, screen.max, 'minimap src max is real screen, not extended domain (unextended)');
    assertArrayClose(plan(cfg, extended).minimap.src.min, screen.min, 'minimap src min is real screen, not extended domain (extended)');
    assertArrayClose(plan(cfg, extended).minimap.src.max, screen.max, 'minimap src max is real screen, not extended domain (extended)');

    // With extend on and the center pushed to a screen corner, the viewport
    // reaches past the real screen edge — the indicator must stay clamped to
    // the minimap's own dst box rather than drawing outside it.
    const edgeExtended = stateWith({
        k: 0.5, extend: true, center: [0.0, 0.0],
        minimap: {enabled: true, snap: Corner.BottomRight, frac: 0.2},
    });
    const edgeDst = minimapDst(cfg, edgeExtended);
    const edgeIndicator = indicator(cfg, edgeExtended);
    assertTrue(edgeIndicator !== null, 'indicator present at extended screen edge');
    assertTrue(
        edgeIndicator.min[0] >= edgeDst.min[0] - 1e-9 && edgeIndicator.min[1] >= edgeDst.min[1] - 1e-9 &&
        edgeIndicator.max[0] <= edgeDst.max[0] + 1e-9 && edgeIndicator.max[1] <= edgeDst.max[1] + 1e-9,
        'indicator stays within minimap dst bounds even when extend pushes the viewport past the screen edge');
}

// ==== mapRectThroughPass ====

{
    const identityPass = {
        src: {min: [0.0, 0.0], max: [100.0, 100.0]},
        dstOut: {min: [0.0, 0.0], max: [100.0, 100.0]},
    };
    const same = mapRectThroughPass(identityPass, {min: [10.0, 20.0], max: [30.0, 40.0]});
    assertArrayClose(same.min, [10.0, 20.0], 'identity pass leaves rect unchanged (min)');
    assertArrayClose(same.max, [30.0, 40.0], 'identity pass leaves rect unchanged (max)');

    // src is a 200x100 rect mapped onto a 100x100 dst (2x downscale on X,
    // 1x on Y), dst offset by (50, 0).
    const pass = {
        src: {min: [0.0, 0.0], max: [200.0, 100.0]},
        dstOut: {min: [50.0, 0.0], max: [150.0, 100.0]},
    };
    const mapped = mapRectThroughPass(pass, {min: [100.0, 25.0], max: [200.0, 75.0]});
    assertArrayClose(mapped.min, [100.0, 25.0], 'scaled pass maps rect min correctly');
    assertArrayClose(mapped.max, [150.0, 75.0], 'scaled pass maps rect max correctly');
}

// ==== plan ====

{
    const cfg = defaultConfig();
    const st = defaultState();
    const p = plan(cfg, st);
    assertArrayClose(p.main.dstOut.min, [0.0, 0.0], 'main pass dst min at k=1');
    assertArrayClose(p.main.dstOut.max, cfg.output, 'main pass dst max at k=1');
    assertClose(rectWidth(p.main.src), cfg.output[0], 'main pass src width at k=1');
    assertClose(rectHeight(p.main.src), cfg.output[1], 'main pass src height at k=1');

    const pDisabled = plan(cfg, stateWith({}));
    assertTrue(pDisabled.minimap === null, 'minimap pass null when disabled');
    assertTrue(pDisabled.indicator === null, 'indicator null when disabled');

    const pEnabled = plan(cfg, stateWith({k: 0.5, minimap: {enabled: true, snap: Corner.BottomRight, frac: 0.2}}));
    assertTrue(pEnabled.minimap !== null, 'minimap pass present when enabled and zoomed in');
    assertTrue(pEnabled.indicator !== null, 'indicator present when enabled and zoomed in');

    const pEnabledButUnzoomed = plan(
        cfg, stateWith({minimap: {enabled: true, snap: Corner.BottomRight, frac: 0.2}})); // k defaults to 1.0
    assertTrue(pEnabledButUnzoomed.minimap === null, 'minimap pass null at k=1 even when enabled');
    assertTrue(pEnabledButUnzoomed.indicator === null, 'indicator null at k=1 even when enabled');
}

// ==== step ====

{
    const cfg = cfgWith({output: [1000.0, 800.0]});

    // A state that already satisfies I1 for cfg — defaultState()'s hardcoded
    // center is only valid for its own default output.
    function validState() {
        const st = defaultState();
        const center = admissible(cfg, st).min;
        return {...st, center, pointer: [...center]};
    }

    {
        let st = {...validState(), k: cfg.kBounds[1]};
        st = {...st, center: admissible(cfg, st).min};
        let prevK = st.k;
        let iterations = 0;
        while (iterations++ < 10000) {
            const next = step(cfg, st, {type: 'ZoomIn'});
            if (next.k === prevK) {
                assertStatesEqual(step(cfg, next, {type: 'ZoomIn'}), next,
                    'zoom in at floor is identity');
                break;
            }
            assertTrue(next.k < prevK, 'zoom in strictly decreases k');
            prevK = next.k;
            st = next;
        }
    }

    {
        const st = validState();
        const next = step(cfg, st, {type: 'ZoomPreset', index: 999});
        assertEqual(next.k, st.k, 'zoom preset out of range is noop on k');
    }

    {
        const st = validState();
        const next = step(cfg, st, {type: 'ZoomSet', value: NaN});
        assertEqual(next.k, st.k, 'zoom set NaN is noop on k');
    }

    {
        const st = validState();
        const pressed = step(cfg, st, {type: 'Look', dir: Dir.Left, pressed: true});
        const released = step(cfg, pressed, {type: 'Look', dir: Dir.Left, pressed: false});
        assertStatesEqual(released, st, 'look round trip is identity');
    }

    {
        const st = validState();
        const both = step(cfg,
            step(cfg, st, {type: 'Look', dir: Dir.Left, pressed: true}),
            {type: 'Look', dir: Dir.Up, pressed: true});
        const he = halfExtent(cfg, both);
        const l = dirUnit(Dir.Left);
        const u = dirUnit(Dir.Up);
        assertArrayClose(both.look,
            [cfg.lookFrac * he[0] * (l[0] + u[0]), cfg.lookFrac * he[1] * (l[1] + u[1])],
            'two looks compose additively');
    }

    {
        const st = validState();
        const twice = step(cfg, step(cfg, st, {type: 'ToggleMinimap'}), {type: 'ToggleMinimap'});
        assertStatesEqual(twice, st, 'toggle minimap twice is identity');
    }

    {
        const st = validState();
        const twice = step(cfg, step(cfg, st, {type: 'ToggleExtend'}), {type: 'ToggleExtend'});
        assertStatesEqual(twice, st, 'toggle extend twice is identity');
    }

    {
        const st = {...defaultState(), center: admissible(cfg, defaultState()).min};
        const next = step(cfg, st, {type: 'PointerAbs', pos: [...st.center]});
        assertArrayClose(next.center, st.center, 'pointer inside dead zone leaves center unchanged');
    }

    {
        // releaseAllLooks matches manually releasing each held direction.
        const st0 = validState();
        const held = step(cfg,
            step(cfg, st0, {type: 'Look', dir: Dir.Left, pressed: true}),
            {type: 'Look', dir: Dir.Down, pressed: true});
        const released = releaseAllLooks(cfg, held);
        assertEqual(released.heldLooks.size, 0, 'releaseAllLooks clears heldLooks');
        assertArrayClose(released.look, [0.0, 0.0], 'releaseAllLooks zeroes look offset');
    }
}

// ==== property tests: random walks, invariants after every step ====
// Deterministic PRNG (mulberry32) so failures reproduce; not Math.random().

function mulberry32(seed) {
    let a = seed >>> 0;
    return function () {
        a |= 0;
        a = (a + 0x6D2B79F5) | 0;
        let t = Math.imul(a ^ (a >>> 15), 1 | a);
        t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
        return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
}

function randRange(rng, lo, hi) {
    return lo + rng() * (hi - lo);
}

function randomEvent(rng, cfg) {
    const kinds = [
        'ZoomIn', 'ZoomOut', 'ZoomPreset', 'ZoomSet', 'Look', 'ToggleMinimap',
        'SnapMinimap', 'MinimapBigger', 'MinimapSmaller', 'ToggleExtend',
        'SetSensitivity', 'PointerAbs', 'PointerRel',
    ];
    const kind = kinds[Math.floor(rng() * kinds.length)];
    const dirs = [Dir.Left, Dir.Right, Dir.Up, Dir.Down];
    const corners = [Corner.TopLeft, Corner.TopRight, Corner.BottomLeft, Corner.BottomRight];
    const wideRange = () => [
        randRange(rng, -cfg.output[0], 2 * cfg.output[0]),
        randRange(rng, -cfg.output[1], 2 * cfg.output[1]),
    ];

    switch (kind) {
    case 'ZoomPreset':
        return {type: kind, index: Math.floor(randRange(rng, -1, cfg.presets.length + 1))};
    case 'ZoomSet':
        return {type: kind, value: randRange(rng, -1, 2)};
    case 'Look':
        return {type: kind, dir: dirs[Math.floor(rng() * 4)], pressed: rng() < 0.5};
    case 'SnapMinimap':
        return {type: kind, corner: corners[Math.floor(rng() * 4)]};
    case 'SetSensitivity':
        return {type: kind, value: randRange(rng, -0.5, 1.5)};
    case 'PointerAbs':
        return {type: kind, pos: wideRange()};
    case 'PointerRel':
        return {type: kind, delta: [randRange(rng, -50, 50), randRange(rng, -50, 50)]};
    default:
        return {type: kind};
    }
}

{
    const cfg = cfgWith({output: [1000.0, 800.0]});
    const WALKS = 20;
    const STEPS_PER_WALK = 300;

    for (let w = 0; w < WALKS; w++) {
        const rng = mulberry32(0xC0FFEE + w);
        let st = defaultState();

        for (let i = 0; i < STEPS_PER_WALK; i++) {
            const ev = randomEvent(rng, cfg);
            st = step(cfg, st, ev);

            // I1: viewport ⊆ domain, always.
            const v = viewport(cfg, st);
            const d = domain(cfg, st);
            assertTrue(
                v.min[0] >= d.min[0] - 1e-6 && v.min[1] >= d.min[1] - 1e-6 &&
                v.max[0] <= d.max[0] + 1e-6 && v.max[1] <= d.max[1] + 1e-6,
                `walk ${w} step ${i} (${ev.type}): I1 viewport subseteq domain`);

            // I2: |V| has the (k*W, k*H) shape.
            assertClose(rectWidth(v), st.k * cfg.output[0],
                `walk ${w} step ${i} (${ev.type}): I2 viewport width`, 1e-6);
            assertClose(rectHeight(v), st.k * cfg.output[1],
                `walk ${w} step ${i} (${ev.type}): I2 viewport height`, 1e-6);

            // I8: step is total — k, sensitivity, minimap.frac always finite
            // and in bounds no matter what garbage the event carried.
            assertTrue(Number.isFinite(st.k) && st.k >= cfg.kBounds[0] && st.k <= cfg.kBounds[1],
                `walk ${w} step ${i} (${ev.type}): I8 k stays in bounds`);
            assertTrue(Number.isFinite(st.sensitivity) && st.sensitivity >= 0 && st.sensitivity <= 1,
                `walk ${w} step ${i} (${ev.type}): I8 sensitivity stays in bounds`);
            assertTrue(
                Number.isFinite(st.minimap.frac) &&
                st.minimap.frac >= cfg.minimapFracBounds[0] &&
                st.minimap.frac <= cfg.minimapFracBounds[1],
                `walk ${w} step ${i} (${ev.type}): I8 minimap.frac stays in bounds`);
        }
    }
}

print(`\n${passed} passed, ${failed} failed`);
if (failed > 0) {
    throw new Error(`${failed} test(s) failed:\n  ${failures.join('\n  ')}`);
}
