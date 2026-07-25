#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(test)]
extern crate std;

mod config;
mod derive;
mod dir;
mod event;
mod geom;
mod minimap;
mod plan;
mod state;
mod step;

pub use config::Config;
pub use derive::{admissible, dead_zone, domain, half_extent, viewport};
pub use dir::{Dir, Edge};
pub use event::Event;
pub use geom::Rect;
pub use plan::{plan, Pass, RenderPlan};
pub use state::{Minimap, State};
pub use step::{release_all_looks, step};
