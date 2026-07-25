// The only file that talks to Main.magnifier's ZoomRegion API. Takes a
// RenderPlan from state.js's plan() and pushes it onto live ZoomRegions — no
// geometry logic lives here, it's all precomputed by state.js.
//
// state.js's Rect coordinates are output-relative ([0,W]x[0,H]); ZoomRegion's
// ROI/viewport are absolute desktop coordinates, so every rect gets offset by
// the monitor's own (x, y) origin before being handed over.

export function toAbsoluteRect(rect, origin) {
    return {
        x: rect.min[0] + origin[0],
        y: rect.min[1] + origin[1],
        width: rect.max[0] - rect.min[0],
        height: rect.max[1] - rect.min[1],
    };
}

export function applyMain(region, mainPass, origin) {
    region.setROI(toAbsoluteRect(mainPass.src, origin));
}

// The minimap's destination (viewport) only changes on snap/resize events,
// not every step — avoid calling setViewPort on every pointer-driven tick
// (it recreates region geometry) by remembering what was last applied.
const lastMinimapViewport = new WeakMap();

function rectsEqual(a, b) {
    return !!a && !!b && a.x === b.x && a.y === b.y &&
        a.width === b.width && a.height === b.height;
}

export function applyMinimap(region, minimapPass, origin) {
    const dst = toAbsoluteRect(minimapPass.dstOut, origin);
    if (!rectsEqual(lastMinimapViewport.get(region), dst)) {
        region.setViewPort(dst);
        lastMinimapViewport.set(region, dst);
    }
    region.setROI(toAbsoluteRect(minimapPass.src, origin));
}

// ZoomRegion's own actors attach directly to global.stage (confirmed from
// gnome-46 source: `_magView` is added via `global.stage.add_child`, never to
// Main.uiGroup — which makes sense, since Main.uiGroup is what gets cloned;
// an overlay actor added *there* would be part of the magnified scene
// content instead of drawn on top of it). Every overlay actor (indicator,
// dead-zone flash boxes/label) must live on global.stage too, added after
// both ZoomRegions so it paints on top of them.
export function positionRect(actor, rect, origin) {
    if (!rect) {
        actor.hide();
        return;
    }
    const r = toAbsoluteRect(rect, origin);
    actor.set_position(r.x, r.y);
    actor.set_size(r.width, r.height);
    actor.show();
}

export function applyIndicator(actor, indicatorRect, origin) {
    positionRect(actor, indicatorRect, origin);
}
