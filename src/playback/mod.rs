//! Playing audio: the queue, the listening history and the engine thread.
//!
//! The submodules are `pub(crate)`: the facade below is the whole public
//! surface, so nothing outside can couple to the engine's internals.

mod covers;
pub(crate) mod engine;
pub(crate) mod history;
pub(crate) mod plays;
pub(crate) mod queue;

pub use covers::CoverKeys;
pub use engine::{spawn, Bands, Cmd, Options, PlaybackEvent};
pub use history::{load_history, save_history};
pub use plays::Plays;
pub use queue::{
    bare_files, clock_rng, give_back, Draw, Origin, Queue, Repeat, Shared, Source, Taken, Wanted,
};
