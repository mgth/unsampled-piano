//! The technician's passes, shared by the compare tool
//! (`unsampled-piano-compare`) and the player: the model's notes rendered
//! offline as the compare tool hears them, their partials measured at the
//! attack, and the pass that places the treble's hammers from them
//! (docs/technician.md, "The strike point"). Both programs run the same
//! code here, so a preset gets the same strike table from the compare
//! tool's `--strike none --strike-target even` and from the player's
//! button.

pub mod jobs;
pub mod keyboard;
pub mod partials;
pub mod render;
pub mod strike;

pub use jobs::{Cancelled, Progress};
