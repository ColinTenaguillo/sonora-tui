//! How loud a song is along its length, as bars on its page, the way
//! SoundCloud draws it and Sonora after it: filled as far as it has
//! played, with a mark under each moment somebody commented at, and what
//! they said as playback passes them.

use std::time::Duration;

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::carousel::truncate;
use super::commentsview;
use super::nowplaying::format_time;
use super::theme::Palette;
use crate::catalogue::Waveform;

/// How many rows the bars stand on, and how many steps of height a row
/// has.
const ROWS: usize = 2;
const EIGHTHS: usize = 8;
const BARS: [&str; EIGHTHS + 1] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

/// How much of the height the quiet end of a song's own range keeps once
/// its levels are spread over that range, and how much of the song counts
/// as quieter than that end: Sonora's.
const QUIET: f32 = 0.2;
const QUIET_SHARE: f32 = 0.1;

/// How many steps of `h` and `l` the song runs for: Sonora's step for a
/// keyboard, a twentieth of it.
const STEPS: u32 = 20;

/// `at` moved a step on along a song of `length`, or back.
pub fn stepped(at: Duration, length: Duration, on: bool) -> Duration {
    let step = length / STEPS;
    match on {
        true => (at + step).min(length),
        false => at.saturating_sub(step),
    }
}

/// The waveform of a song of `length` on `width` columns: its bars, the
/// marks of its comments under them, and under those what is said at the
/// moment `picked` where the cursor is on it, else at the one `played`.
/// Both last rows stand even where they are empty, so what follows keeps
/// its place as the song plays.
pub fn lines(
    wave: &Waveform,
    length: Duration,
    played: Option<Duration>,
    picked: Option<Duration>,
    width: u16,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let columns = usize::from(width);
    let column = |at: Duration| {
        let along = (at.div_duration_f32(length) * f32::from(width)) as usize;
        along.min(columns.saturating_sub(1))
    };
    let (head, lit) = (played.map(column), picked.map(column));
    let range = range(&wave.levels);
    let height = |bar: usize| height(spread(level(&wave.levels, bar, columns), range));
    let heights: Vec<usize> = (0..columns).map(height).collect();
    let style = |bar: usize| {
        let fg = match head.is_some_and(|head| bar <= head) {
            true => palette.accent,
            false => palette.dim,
        };
        // The bar takes the text's colour: full, it covers its ground.
        match lit == Some(bar) {
            true => Style::default().fg(palette.text).bg(palette.selection),
            false => Style::default().fg(fg),
        }
    };
    let row = |row: usize| {
        let under = (ROWS - 1 - row) * EIGHTHS;
        let bar = |(bar, height): (usize, &usize)| {
            let filled = height.saturating_sub(under).min(EIGHTHS);
            Span::styled(BARS[filled], style(bar))
        };
        Line::from(heights.iter().enumerate().map(bar).collect::<Vec<_>>())
    };
    let mut lines: Vec<Line<'static>> = (0..ROWS).map(row).collect();
    let marked: std::collections::HashSet<usize> =
        (wave.pinned.iter().filter_map(|comment| comment.at))
            .map(column)
            .collect();
    let mark = |bar: usize| match marked.contains(&bar) {
        true => '•',
        false => ' ',
    };
    let marks: String = (0..columns).map(mark).collect();
    lines.push(Line::styled(marks, palette.subtitle()));
    lines.push(said(wave, length, played, picked, width, palette));
    lines
}

/// What is said at the moment picked, after that moment, or at the one
/// playing.
fn said(
    wave: &Waveform,
    length: Duration,
    played: Option<Duration>,
    picked: Option<Duration>,
    width: u16,
    palette: &Palette,
) -> Line<'static> {
    // A step passes over several moments: the last of them is told.
    let comment = match (picked, played) {
        (Some(at), _) => commentsview::latest(&wave.pinned, at, length / STEPS),
        (None, Some(at)) => commentsview::passing(&wave.pinned, at),
        (None, None) => None,
    };
    let time = picked.map(|at| format!("{}  ", format_time(at)));
    let room = width.saturating_sub(time.as_ref().map_or(0, |time| time.len() as u16));
    let words = comment.map(|comment| {
        let body: Vec<&str> = comment.body.split_whitespace().collect();
        truncate(
            &format!("{}: {}", comment.author.name, body.join(" ")),
            room,
        )
    });
    let time = time.map(|time| Span::styled(time, palette.accent_text()));
    let words = words.map(|words| Span::styled(words, palette.subtitle()));
    Line::from([time, words].into_iter().flatten().collect::<Vec<_>>())
}

/// How many eighths of a row a bar of `share` of the full height fills:
/// one at the least, so silence still shows where the song runs.
fn height(share: f32) -> usize {
    ((share * (ROWS * EIGHTHS) as f32).round() as usize).max(1)
}

/// How loud the song is across bar `bar` of `count`: the loudest of the
/// `levels` that fall on it, so a short peak is not lost between two bars.
fn level(levels: &[f32], bar: usize, count: usize) -> f32 {
    let from = bar * levels.len() / count.max(1);
    let to = ((bar + 1) * levels.len() / count.max(1)).max(from + 1);
    let across = levels.get(from..to.min(levels.len())).unwrap_or_default();
    across.iter().copied().fold(0., f32::max)
}

/// The range a song's levels are spread over: from the level its quietest
/// tenth stays under up to its loudest. A mastered song sits near full
/// loudness all along, so drawn as it is its waveform is one slab.
fn range(levels: &[f32]) -> (f32, f32) {
    let mut sorted = levels.to_vec();
    sorted.sort_by(f32::total_cmp);
    let low = sorted.get((sorted.len() as f32 * QUIET_SHARE) as usize);
    let high = sorted.last();
    (
        low.copied().unwrap_or_default(),
        high.copied().unwrap_or_default(),
    )
}

/// How tall `level` draws within a song whose levels span `low` to
/// `high`, as a share of the full height: the range itself fills what is
/// above `QUIET`, and anything quieter shrinks from there towards nothing.
fn spread(level: f32, (low, high): (f32, f32)) -> f32 {
    if high <= low {
        return level;
    }
    match level < low {
        true => QUIET * level / low,
        false => QUIET + (1. - QUIET) * (level - low) / (high - low),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loud_song_is_spread_over_its_own_range() {
        let over = (0.8, 1.);
        assert_eq!(spread(1., over), 1.);
        assert_eq!(spread(0.8, over), QUIET);
        assert!((spread(0.4, over) - QUIET / 2.).abs() < f32::EPSILON);
        assert_eq!(spread(0., over), 0.);
        // A song of one level has no range to spread over.
        assert_eq!(spread(0.5, (0.5, 0.5)), 0.5);
        // The quietest tenth is under the range, one dip in ten.
        let mut levels = vec![0.9; 10];
        levels[4] = 0.1;
        levels[7] = 1.;
        assert_eq!(range(&levels), (0.9, 1.));
        assert_eq!(range(&[]), (0., 0.));
    }

    #[test]
    fn a_bar_is_as_tall_as_the_loudest_moment_across_it() {
        let levels = [0.1, 0.9, 0.2, 0.3];
        assert_eq!(level(&levels, 0, 2), 0.9);
        assert_eq!(level(&levels, 1, 2), 0.3);
        // More bars than levels: each level goes on over several.
        let wide: Vec<f32> = (0..8).map(|bar| level(&levels, bar, 8)).collect();
        assert_eq!(wide, [0.1, 0.1, 0.9, 0.9, 0.2, 0.2, 0.3, 0.3]);
        assert_eq!((height(0.), height(0.5), height(1.)), (1, 8, 16));
    }

    #[test]
    fn a_step_along_the_song_stops_at_its_ends() {
        let (length, at) = (Duration::from_secs(200), Duration::from_secs);
        assert_eq!(stepped(at(50), length, true).as_secs(), 60);
        assert_eq!(stepped(at(50), length, false).as_secs(), 40);
        assert_eq!(stepped(at(195), length, true), length);
        assert_eq!(stepped(at(5), length, false), Duration::ZERO);
    }
}
