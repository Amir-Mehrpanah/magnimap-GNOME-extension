use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use smithay::desktop::{PopupManager, Space, Window};
use smithay::input::keyboard::{Keycode, XkbConfig};
use smithay::input::pointer::PointerHandle;
use smithay::input::{Seat, SeatState};
use smithay::reexports::calloop::generic::Generic;
use smithay::reexports::calloop::{Interest, LoopHandle, Mode, PostAction};
use smithay::reexports::wayland_server::backend::{ClientData, ClientId, DisconnectReason};
use smithay::reexports::wayland_server::{Display, DisplayHandle};
use smithay::utils::{Clock, Monotonic};
use smithay::wayland::compositor::CompositorClientState;
use smithay::wayland::compositor::CompositorState;
use smithay::wayland::output::OutputManagerState;
use smithay::wayland::shell::xdg::XdgShellState;
use smithay::wayland::shm::ShmState;
use smithay::wayland::socket::ListeningSocketSource;

/// Trimmed down from anvil's `AnvilState`: only what's needed for a single
/// output, `xdg_shell`, and keyboard/pointer forwarding. Everything
/// desktop-shell-specific (SSD, XWayland, DnD, layer-shell, primary
/// selection, activation, decoration...) is deliberately absent — see §0's
/// non-goals list in magnifier-compositor-plan.md.
pub struct ZoomWm {
    pub display_handle: DisplayHandle,
    pub loop_handle: LoopHandle<'static, ZoomWm>,
    pub running: Arc<AtomicBool>,

    pub space: Space<Window>,
    pub popups: PopupManager,

    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub shm_state: ShmState,
    /// Never read again after construction, but must be kept alive — it
    /// owns the `xdg-output` global registered with the display.
    #[allow(dead_code)]
    pub output_manager_state: OutputManagerState,
    pub seat_state: SeatState<ZoomWm>,
    pub seat: Seat<ZoomWm>,
    pub pointer: PointerHandle<ZoomWm>,
    /// Reserved for M3+ (frame-callback timing via `pre_repaint`/`post_repaint`,
    /// mirroring anvil); unused by this scaffold's render loop.
    #[allow(dead_code)]
    pub clock: Clock<Monotonic>,

    /// zoomwm's own payload — the pure geometry/state-machine core, driven
    /// by hotkeys (`input.rs`), real pointer motion, or `zoomctl` IPC
    /// injection (this crate's `ipc` module).
    pub zoom_cfg: zoomcore::Config,
    pub zoom_state: zoomcore::State,

    pub keymap: crate::keymap::Keymap,
    /// keycode -> the `Action` its press resolved to, so the matching
    /// release intercepts unconditionally rather than re-resolving from
    /// (possibly different by then) current modifiers — see `input.rs`.
    pub intercepted_keys: HashMap<Keycode, crate::keymap::Action>,
}

#[derive(Debug, Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

impl ZoomWm {
    /// Mirrors anvil's `AnvilState::init`: creates every protocol global,
    /// inserts the wayland client-socket source and the display-FD pump
    /// into `handle`, and sets up a seat with keyboard + pointer.
    pub fn new(
        display: Display<ZoomWm>,
        handle: LoopHandle<'static, ZoomWm>,
        zoom_cfg: zoomcore::Config,
        zoom_state: zoomcore::State,
        keymap: crate::keymap::Keymap,
    ) -> Self {
        let dh = display.handle();

        let socket = ListeningSocketSource::new_auto().expect("failed to create wayland socket");
        let socket_name = socket.socket_name().to_string_lossy().into_owned();
        handle
            .insert_source(socket, |client_stream, _, state: &mut ZoomWm| {
                if let Err(err) = state
                    .display_handle
                    .insert_client(client_stream, Arc::new(ClientState::default()))
                {
                    tracing::warn!("error adding wayland client: {err}");
                }
            })
            .expect("failed to init the wayland socket source");
        tracing::info!(name = socket_name, "listening on wayland socket");

        handle
            .insert_source(
                Generic::new(display, Interest::READ, Mode::Level),
                |_, display, state: &mut ZoomWm| {
                    // Safety: `display` is not dropped while registered in the loop.
                    unsafe {
                        display.get_mut().dispatch_clients(state).unwrap();
                    }
                    Ok(PostAction::Continue)
                },
            )
            .expect("failed to init the wayland display source");

        let compositor_state = CompositorState::new::<Self>(&dh);
        let xdg_shell_state = XdgShellState::new::<Self>(&dh);
        let shm_state = ShmState::new::<Self>(&dh, vec![]);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&dh);
        let mut seat_state = SeatState::new();

        let mut seat = seat_state.new_wl_seat(&dh, "seat0");
        let pointer = seat.add_pointer();
        seat.add_keyboard(XkbConfig::default(), 200, 25)
            .expect("failed to initialize the keyboard");

        ZoomWm {
            display_handle: dh,
            loop_handle: handle,
            running: Arc::new(AtomicBool::new(true)),
            space: Space::default(),
            popups: PopupManager::default(),
            compositor_state,
            xdg_shell_state,
            shm_state,
            output_manager_state,
            seat_state,
            seat,
            pointer,
            clock: Clock::new(),
            zoom_cfg,
            zoom_state,
            keymap,
            intercepted_keys: HashMap::new(),
        }
    }
}
