use smithay::backend::input::{
    AbsolutePositionEvent, Event as _, InputBackend, InputEvent, KeyState, KeyboardKeyEvent,
    PointerButtonEvent,
};
use smithay::input::keyboard::FilterResult;
use smithay::input::pointer::{ButtonEvent, MotionEvent};
use smithay::utils::SERIAL_COUNTER;

use crate::state::ZoomWm;

impl ZoomWm {
    /// Keyboard/pointer forwarding, with hotkey interception (magnifier-
    /// compositor-plan.md §5: "intercept at the seat level before focus
    /// dispatch").
    ///
    /// Symmetry between press and release is structural, not incidental: a
    /// press is intercepted iff `keymap.lookup` matches, and a release is
    /// intercepted iff its keycode is still in `intercepted_keys` —
    /// deliberately *not* a fresh `keymap.lookup` on the release, since the
    /// physical modifier keys may no longer be held by release time (e.g.
    /// the user lifts Alt before the arrow key). Resolving from what the
    /// press *was* is the only way to guarantee "if the press was swallowed,
    /// the release must be too" (per the spec's key-leak note).
    pub fn process_input_event<B: InputBackend>(&mut self, event: InputEvent<B>) {
        match event {
            InputEvent::Keyboard { event } => {
                let keycode = event.key_code();
                let key_state = event.state();
                let serial = SERIAL_COUNTER.next_serial();
                let time = event.time_msec();
                let keyboard = self.seat.get_keyboard().expect("no keyboard on seat");
                keyboard.input::<(), _>(
                    self,
                    keycode,
                    key_state,
                    serial,
                    time,
                    |zoomwm, mods, handle| match key_state {
                        KeyState::Pressed => {
                            match zoomwm.keymap.lookup(mods, handle.modified_sym()) {
                                Some(action) => {
                                    zoomwm.zoom_state = zoomcore::step(
                                        &zoomwm.zoom_cfg,
                                        &zoomwm.zoom_state,
                                        action.press_event(),
                                    );
                                    zoomwm.intercepted_keys.insert(keycode, action);
                                    FilterResult::Intercept(())
                                }
                                None => FilterResult::Forward,
                            }
                        }
                        KeyState::Released => match zoomwm.intercepted_keys.remove(&keycode) {
                            Some(action) => {
                                if let Some(release_event) = action.release_event() {
                                    zoomwm.zoom_state = zoomcore::step(
                                        &zoomwm.zoom_cfg,
                                        &zoomwm.zoom_state,
                                        release_event,
                                    );
                                }
                                FilterResult::Intercept(())
                            }
                            None => FilterResult::Forward,
                        },
                    },
                );
            }
            InputEvent::PointerMotionAbsolute { event } => {
                let Some(output) = self.space.outputs().next().cloned() else {
                    return;
                };
                let output_geo = self.space.output_geometry(&output).unwrap();
                let pos = event.position_transformed(output_geo.size) + output_geo.loc.to_f64();
                let serial = SERIAL_COUNTER.next_serial();
                let under = self.space.element_under(pos).and_then(|(window, loc)| {
                    window
                        .surface_under(pos - loc.to_f64(), smithay::desktop::WindowSurfaceType::ALL)
                        .map(|(surface, surf_loc)| (surface, (surf_loc + loc).to_f64()))
                });
                let pointer = self.pointer.clone();
                pointer.motion(
                    self,
                    under,
                    &MotionEvent {
                        location: pos,
                        serial,
                        time: event.time_msec(),
                    },
                );
                pointer.frame(self);
            }
            InputEvent::PointerButton { event } => {
                let serial = SERIAL_COUNTER.next_serial();
                let button = event.button_code();
                let button_state = event.state();
                let pointer = self.pointer.clone();
                pointer.button(
                    self,
                    &ButtonEvent {
                        button,
                        state: button_state,
                        serial,
                        time: event.time_msec(),
                    },
                );
                pointer.frame(self);
            }
            _ => {}
        }
    }
}
