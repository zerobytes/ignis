//! Granular stones: many convex bodies with contact, friction, stacking and
//! removal. `document` is the authored data stored in the scene, `solver` the
//! runtime the simulation steps. `run` opens the standalone laboratory window.
pub mod document;
mod queries;
pub mod solver;
mod window;

pub use window::run;
