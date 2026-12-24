//! The spinner on a message that waits: a dot sliding back and forth
//! between two faint ones, `●··`, `·●·`, `··●`, `·●·`, as lazygit draws
//! its own beside "Pushing". The frame comes from the clock rather than
//! from state: the screen is redrawn on every tick, about ten times a
//! second at the least, so a message that stands long enough to be read
//! moves every eighth of a second. It stays still in the unit tests, which
//! may compare two screens drawn as far apart as a busy machine makes them.

use std::borrow::Cow;
use std::sync::OnceLock;
use std::time::Instant;

const FRAMES: [&str; 4] = ["●··", "·●·", "··●", "·●·"];
const STEP_MS: u128 = 125;

/// The frame for now.
pub fn spinner() -> &'static str {
    static START: OnceLock<Instant> = OnceLock::new();
    let elapsed = START.get_or_init(Instant::now).elapsed().as_millis();
    frame(if cfg!(test) { 0 } else { elapsed })
}

fn frame(elapsed: u128) -> &'static str {
    FRAMES[((elapsed / STEP_MS) % FRAMES.len() as u128) as usize]
}

/// `text` with a trailing ellipsis replaced by the spinner; anything else
/// untouched, so a finished message is drawn as written.
pub fn animated(text: &str) -> Cow<'_, str> {
    match text.strip_suffix('…') {
        Some(head) => format!("{head} {}", spinner()).into(),
        None => text.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_slides_to_the_end_and_back() {
        let shown = [0, 124, 125, 250, 375, 500].map(frame);
        assert_eq!(shown, ["●··", "●··", "·●·", "··●", "·●·", "●··"]);
    }

    #[test]
    fn only_an_ellipsis_spins() {
        assert_eq!(animated("Searching…"), "Searching ●··");
        assert_eq!(animated("added to Road"), "added to Road");
    }
}
