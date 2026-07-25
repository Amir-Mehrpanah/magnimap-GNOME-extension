#!/usr/bin/env bash
# zoomcore must stay a pure geometry/state-machine crate: zero graphics, zero
# windowing, zero I/O anywhere in its resolved dependency tree (see
# magnifier-compositor-plan.md, "Core" row in the decisions table). This
# checks the *normal* + *build* dependency closure only -- dev-dependencies
# (proptest) are test-only and are not part of what zoomcore actually ships.
set -euo pipefail

FORBIDDEN=(
    wayland smithay drm gbm pixman wgpu vulkan ash egl glutin glow
    x11rb xcb libinput winit xkbcommon udev
)

TREE=$(cargo tree -p zoomcore -e normal,build --prefix none)

FAIL=0
for pat in "${FORBIDDEN[@]}"; do
    if grep -qi "$pat" <<<"$TREE"; then
        echo "FORBIDDEN dependency matching '$pat' found in zoomcore's tree:" >&2
        grep -i "$pat" <<<"$TREE" >&2
        FAIL=1
    fi
done

if [ "$FAIL" -ne 0 ]; then
    echo "zoomcore must have zero graphics/windowing dependencies. See §2 of magnifier-compositor-plan.md." >&2
    exit 1
fi

echo "OK: zoomcore dependency tree is clean."
