//! Nested (dev) backend: a winit window standing in for a real output.
//!
//! Not a `calloop`-integrated source — like anvil, this is a bespoke pump
//! loop that calls `winit.dispatch_new_events` then renders, then services
//! everything else (wayland sockets, the zoomctl socket) via a single
//! `event_loop.dispatch(1ms)` per iteration. Full-frame rendering only, no
//! damage-tracking optimization — matches M2's explicit scope (§8: damage
//! tracking is M8, behind a flag).
//!
//! M3: the render pass now consumes `zoomcore::plan()` — every element is
//! wrapped in `Relocate`/`Rescale` (translate by `-min(viewport)`, scale by
//! `1/K`), reproducing `φ_c(x) = (x - min(V)) / K` exactly. `plan.minimap`/
//! `plan.indicator` are untouched here — that's M4.

use std::sync::atomic::Ordering;
use std::time::Duration;

use smithay::backend::renderer::damage::{Error as OutputDamageTrackerError, OutputDamageTracker};
use smithay::backend::renderer::element::solid::SolidColorRenderElement;
use smithay::backend::renderer::element::utils::{
    CropRenderElement, Relocate, RelocateRenderElement, RescaleRenderElement,
};
use smithay::backend::renderer::element::{Element, Id, Kind, RenderElement, UnderlyingStorage};
use smithay::backend::renderer::gles::{GlesError, GlesRenderer};
use smithay::backend::renderer::utils::{CommitCounter, DamageSet, OpaqueRegions};
use smithay::backend::renderer::Color32F;
use smithay::backend::winit::{self, WinitEvent};
use smithay::desktop::space::space_render_elements;
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};
use smithay::reexports::calloop::EventLoop;
use smithay::reexports::wayland_server::Display;
use smithay::reexports::winit::platform::pump_events::PumpStatus;
use smithay::utils::{Buffer, Physical, Point, Rectangle, Scale, Size, Transform};

use crate::state::ZoomWm;

pub const OUTPUT_NAME: &str = "zoomwm";

/// A local newtype around `Box<dyn RenderElement<GlesRenderer>>` — needed
/// because Rust's orphan rule forbids implementing `smithay`'s
/// `RenderElement` trait directly on `Box<dyn RenderElement<_>>` (both the
/// trait and the trait-object type are foreign). This lets the per-frame
/// element list mix window elements and the cursor placeholder (two
/// different concrete wrapper types after `Relocate`/`Rescale`/`Crop`)
/// without needing `smithay::render_elements!`'s macro-generated enum.
struct BoxedElement(Box<dyn RenderElement<GlesRenderer>>);

impl Element for BoxedElement {
    fn id(&self) -> &Id {
        self.0.id()
    }
    fn current_commit(&self) -> CommitCounter {
        self.0.current_commit()
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        self.0.src()
    }
    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.0.geometry(scale)
    }
    fn location(&self, scale: Scale<f64>) -> Point<i32, Physical> {
        self.0.location(scale)
    }
    fn transform(&self) -> Transform {
        self.0.transform()
    }
    fn damage_since(
        &self,
        scale: Scale<f64>,
        commit: Option<CommitCounter>,
    ) -> DamageSet<i32, Physical> {
        self.0.damage_since(scale, commit)
    }
    fn opaque_regions(&self, scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        self.0.opaque_regions(scale)
    }
    fn alpha(&self) -> f32 {
        self.0.alpha()
    }
    fn kind(&self) -> Kind {
        self.0.kind()
    }
}

impl RenderElement<GlesRenderer> for BoxedElement {
    fn draw(
        &self,
        frame: &mut <GlesRenderer as smithay::backend::renderer::RendererSuper>::Frame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), GlesError> {
        self.0.draw(frame, src, dst, damage, opaque_regions)
    }

    fn underlying_storage(&self, renderer: &mut GlesRenderer) -> Option<UnderlyingStorage<'_>> {
        self.0.underlying_storage(renderer)
    }
}

pub fn run(
    zoom_cfg: zoomcore::Config,
    keymap: crate::keymap::Keymap,
    initial_k: f64,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut event_loop: EventLoop<ZoomWm> = EventLoop::try_new()?;
    let display: Display<ZoomWm> = Display::new()?;

    let (mut backend, mut winit_events) = winit::init::<GlesRenderer>()
        .map_err(|e| format!("failed to initialize the winit backend: {e}"))?;

    let size = backend.window_size();
    let mode = Mode {
        size,
        refresh: 60_000,
    };
    let output = Output::new(
        OUTPUT_NAME.to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "zoomwm".into(),
            model: "winit".into(),
        },
    );

    // `zoom_cfg.output` must match the *real* output size for `plan()`'s
    // transform to be correct — the winit window's actual size isn't known
    // until here, so it can't be baked into the `Config` passed in from
    // `main.rs`.
    let mut zoom_cfg = zoom_cfg;
    zoom_cfg.output = [size.w as f64, size.h as f64];
    let k = initial_k.clamp(zoom_cfg.k_bounds.0, zoom_cfg.k_bounds.1);
    let center = [zoom_cfg.output[0] / 2.0, zoom_cfg.output[1] / 2.0];
    let zoom_state = zoomcore::State {
        k,
        center,
        pointer: center,
        ..zoomcore::State::default()
    };

    let mut state = ZoomWm::new(display, event_loop.handle(), zoom_cfg, zoom_state, keymap);
    output.create_global::<ZoomWm>(&state.display_handle);
    // The winit backend renders upside-down relative to GL's convention —
    // Flipped180 corrects for that. This is a winit-only quirk; don't copy
    // it for other backends (DRM/udev, M7).
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);
    state.space.map_output(&output, (0, 0));

    crate::ipc::register(&state.loop_handle.clone());

    let mut damage_tracker = OutputDamageTracker::from_output(&output);

    tracing::info!("zoomwm nested (winit) backend running");

    while state.running.load(Ordering::SeqCst) {
        let pump = winit_events.dispatch_new_events(|event| match event {
            WinitEvent::Resized { size, .. } => {
                let mode = Mode {
                    size,
                    refresh: 60_000,
                };
                output.change_current_state(Some(mode), None, None, None);
                output.set_preferred(mode);
                // `plan()` must see the real output size; `viewport()`'s own
                // clamp against `admissible()` keeps `center`/`pointer`
                // valid even though nothing here re-derives them via
                // `zoomcore::step` (no event fires on a plain resize yet).
                state.zoom_cfg.output = [size.w as f64, size.h as f64];
            }
            WinitEvent::Input(event) => state.process_input_event(event),
            _ => {}
        });

        if let PumpStatus::Exit(_) = pump {
            state.running.store(false, Ordering::SeqCst);
            break;
        }

        // `bind()`'s framebuffer holds a mutable borrow of `backend` that
        // lasts until it's dropped; that drop must happen (this inner
        // block ends) before `backend.submit()` below needs its own
        // mutable borrow.
        let plan = zoomcore::plan(&state.zoom_cfg, &state.zoom_state);
        let render_res = {
            let bound = backend.bind();
            match bound {
                Ok((renderer, mut framebuffer)) => {
                    // translate by -min(viewport), then scale by 1/K: this
                    // reproduces phi_c(x) = (x - min(V)) / K exactly (see
                    // module doc). Relocate is innermost, Rescale outermost.
                    let translate = Point::from((
                        (-plan.main.src.min[0]).round() as i32,
                        (-plan.main.src.min[1]).round() as i32,
                    ));
                    let k_scale = Scale::from(1.0 / state.zoom_state.k);
                    let output_size = output.current_mode().map(|m| m.size).unwrap_or_default();
                    let output_rect = Rectangle::from_size(output_size);

                    let mut elements: Vec<BoxedElement> =
                        space_render_elements(renderer, [&state.space], &output, 1.0)
                            .expect("output without mode?")
                            .into_iter()
                            .map(|e| {
                                RelocateRenderElement::from_element(
                                    e,
                                    translate,
                                    Relocate::Relative,
                                )
                            })
                            .map(|e| RescaleRenderElement::from_element(e, (0, 0).into(), k_scale))
                            .filter_map(|e| {
                                CropRenderElement::from_element(e, Scale::from(1.0), output_rect)
                            })
                            .map(|e| BoxedElement(Box::new(e)))
                            .collect();

                    // Cursor: built and pushed through the *same* transform
                    // chain as everything else, so it magnifies with the
                    // scene instead of tracking the real, unscaled pointer —
                    // unlike anvil's own cursor handling (which deliberately
                    // renders outside the transform), that's the one anvil
                    // pattern this compositor must not copy. Flat placeholder
                    // rect for now; real cursor-surface compositing is M5's
                    // job (see the M3 design notes).
                    let cursor_pos = state.pointer.current_location();
                    let cursor_geo = Rectangle::new(
                        Point::from((cursor_pos.x.round() as i32, cursor_pos.y.round() as i32)),
                        Size::from((16, 16)),
                    );
                    let cursor = SolidColorRenderElement::new(
                        Id::new(),
                        cursor_geo,
                        CommitCounter::default(),
                        Color32F::new(1.0, 1.0, 1.0, 1.0),
                        Kind::Unspecified,
                    );
                    let cursor =
                        RelocateRenderElement::from_element(cursor, translate, Relocate::Relative);
                    let cursor = RescaleRenderElement::from_element(cursor, (0, 0).into(), k_scale);
                    if let Some(cursor) =
                        CropRenderElement::from_element(cursor, Scale::from(1.0), output_rect)
                    {
                        elements.push(BoxedElement(Box::new(cursor)));
                    }

                    Some(damage_tracker.render_output(
                        renderer,
                        &mut framebuffer,
                        0,
                        &elements,
                        Color32F::new(0.1, 0.1, 0.1, 1.0),
                    ))
                }
                Err(err) => {
                    tracing::warn!("failed to bind the renderer: {err}");
                    None
                }
            }
        };

        match render_res {
            Some(Ok(result)) => {
                if let Some(damage) = result.damage {
                    if let Err(err) = backend.submit(Some(damage)) {
                        tracing::warn!("failed to submit buffer: {err}");
                    }
                }
            }
            Some(Err(OutputDamageTrackerError::Rendering(err))) => {
                tracing::error!("critical rendering error: {err}");
                state.running.store(false, Ordering::SeqCst);
            }
            Some(Err(err)) => tracing::warn!("rendering error: {err}"),
            None => {}
        }

        if event_loop
            .dispatch(Some(Duration::from_millis(1)), &mut state)
            .is_err()
        {
            state.running.store(false, Ordering::SeqCst);
        } else {
            state.space.refresh();
            state.popups.cleanup();
            state.display_handle.flush_clients()?;
        }
    }

    Ok(())
}
