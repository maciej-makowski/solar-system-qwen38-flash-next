//! solar-wasm: a 3D N-body solar system simulator in Rust + WASM + WebGL2.
//!
//! Pure physics/elements/presets/camera modules compile and unit-test on the
//! host; render/ui/app exist only under wasm32. See PHYSICS.md for the model.

pub mod camera;
pub mod elements;
pub mod physics;
pub mod presets;

#[cfg(target_arch = "wasm32")]
pub mod app;
#[cfg(target_arch = "wasm32")]
pub mod render;
#[cfg(target_arch = "wasm32")]
pub mod ui;
