use smithay::backend::renderer::utils::on_commit_buffer_handler;
use smithay::desktop::Window;
use smithay::input::pointer::PointerTarget;
use smithay::input::{Seat, SeatHandler, SeatState};
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel;
use smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer;
use smithay::reexports::wayland_server::protocol::wl_seat::WlSeat;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::Client;
use smithay::utils::Serial;
use smithay::wayland::buffer::BufferHandler;
use smithay::wayland::compositor::{
    with_states, CompositorClientState, CompositorHandler, CompositorState,
};
use smithay::wayland::output::OutputHandler;
use smithay::wayland::seat::WaylandFocus;
use smithay::wayland::shell::xdg::{
    PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
    XdgToplevelSurfaceData,
};
use smithay::wayland::shm::{ShmHandler, ShmState};
use smithay::{
    delegate_compositor, delegate_output, delegate_seat, delegate_shm, delegate_xdg_shell,
};

use crate::state::{ClientState, ZoomWm};

impl BufferHandler for ZoomWm {
    fn buffer_destroyed(&mut self, _buffer: &WlBuffer) {}
}

impl CompositorHandler for ZoomWm {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client
            .get_data::<ClientState>()
            .expect("unknown client data type")
            .compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);

        if let Some(window) = window_for_surface(&self.space, surface) {
            window.on_commit();
        }

        // The initial xdg_toplevel configure must be sent from inside
        // commit(), not from new_toplevel() — see the gotcha noted in
        // XdgShellHandler::new_toplevel below.
        ensure_initial_configure(surface, &self.space);
    }
}
delegate_compositor!(ZoomWm);

fn window_for_surface(
    space: &smithay::desktop::Space<Window>,
    surface: &WlSurface,
) -> Option<Window> {
    space
        .elements()
        .find(|w| w.wl_surface().as_deref() == Some(surface))
        .cloned()
}

fn ensure_initial_configure(surface: &WlSurface, space: &smithay::desktop::Space<Window>) {
    let Some(window) = window_for_surface(space, surface) else {
        return;
    };
    let Some(toplevel) = window.toplevel() else {
        return;
    };
    let initial_configure_sent = with_states(surface, |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .unwrap()
            .lock()
            .unwrap()
            .initial_configure_sent
    });
    if !initial_configure_sent {
        toplevel.send_configure();
    }
}

impl XdgShellHandler for ZoomWm {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        // Do not send a configure here — the initial configure of an
        // xdg_surface must be sent during commit() if not already
        // configured (ensure_initial_configure above). Sending it here is
        // the classic "nested window never draws" bug.
        let window = Window::new_wayland_window(surface);
        self.space.map_element(window, (0, 0), true);
    }

    fn new_popup(&mut self, _surface: PopupSurface, _positioner: PositionerState) {
        // No popup tracking in this scaffold (M2 is xdg_shell toplevels
        // only, per §0's non-goals for v1).
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: WlSeat, _serial: Serial) {}

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        surface.send_repositioned(token);
    }

    fn move_request(&mut self, _surface: ToplevelSurface, _seat: WlSeat, _serial: Serial) {}

    fn resize_request(
        &mut self,
        _surface: ToplevelSurface,
        _seat: WlSeat,
        _serial: Serial,
        _edges: xdg_toplevel::ResizeEdge,
    ) {
    }
}
delegate_xdg_shell!(ZoomWm);

impl ShmHandler for ZoomWm {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}
delegate_shm!(ZoomWm);

impl OutputHandler for ZoomWm {}
delegate_output!(ZoomWm);

impl SeatHandler for ZoomWm {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<ZoomWm> {
        &mut self.seat_state
    }

    /// Key-leak prevention (magnifier-compositor-plan.md §5): if a physical
    /// look-arrow key is held when keyboard focus moves to a *different*
    /// surface, its eventual key-up is still delivered to (and intercepted
    /// for) *this* compositor via `intercepted_keys` — the OS doesn't retarget
    /// key events mid-press — so `held_looks` wouldn't normally leak from
    /// that alone. This hook exists for the harder case: focus changing
    /// while a key is held is exactly the kind of transition a real user
    /// won't reliably release keys around, so we force-clear proactively
    /// rather than rely on every future code path getting the bookkeeping
    /// right. The udev backend's VT-switch pause hook (Phase 5) will call
    /// the same one-liner for the same reason.
    ///
    /// Note: this only fires on a transition *to* `Some(..)` — smithay's
    /// `KeyboardHandle::set_focus` does not call `focus_changed` when focus
    /// goes to `None` (e.g. the focused window closes). Any future code path
    /// that does `set_focus(None, ..)` must call
    /// `zoomcore::release_all_looks` explicitly at that call site too.
    fn focus_changed(&mut self, _seat: &Seat<Self>, _focused: Option<&WlSurface>) {
        self.zoom_state = zoomcore::release_all_looks(&self.zoom_cfg, &self.zoom_state);
    }
}
delegate_seat!(ZoomWm);

// Ensures `WlSurface` satisfies `SeatHandler`'s focus associated types
// (smithay provides the blanket `PointerTarget`/`KeyboardTarget` impls for
// `WlSurface` directly — confirmed against anvil's own `PointerFocusTarget::WlSurface`
// variant, which just forwards to `WlSurface`'s own impl).
#[allow(dead_code)]
fn _assert_wlsurface_is_a_valid_pointer_target<T: PointerTarget<ZoomWm>>() {}
