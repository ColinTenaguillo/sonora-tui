//! A song's description as its page shows it: its words on lines no wider
//! than their column, and what in it a key acts on, as Sonora's song page
//! lets a web address and a moment of the song be pressed.

use std::ops::Range;
use std::time::Duration;

use super::carousel::{fitting, truncate, wide};

/// Something in a description that enter acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pressed {
    /// A web address, which opens in the browser.
    Link(String),
    /// A moment of the song, which plays from there.
    Moment(Duration),
}

/// What an address on the web starts with, the only kinds a description
/// opens.
const SCHEMES: [&str; 2] = ["https://", "http://"];

/// A run of one line of a description: its text and, where enter acts on
/// it, which of the description's pressed things it is, counted from its
/// start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub pressed: Option<usize>,
}

/// `text` on lines no wider than `width`, a blank between two words, each
/// line of its own starting one: a word is cut across lines only where
/// it is wider than one, as a sentence without blanks is in Japanese,
/// and a web address that is wider is cut short. With them, what in it enter
/// acts on, in order: every web address and, given the song's `length`,
/// every moment within it.
pub fn laid(text: &str, length: Option<Duration>, width: u16) -> (Vec<Vec<Run>>, Vec<Pressed>) {
    let room = usize::from(width);
    let found = pressable(text, length);
    let (mut lines, mut next, mut from) = (Vec::new(), 0, 0);
    for said in text.split('\n') {
        let (mut line, mut used): (Vec<Run>, usize) = (Vec::new(), 0);
        for (at, word) in words(said) {
            let span = from + at..from + at + word.len();
            // At most one in a word, and found in the order they stand.
            let hit = found.get(next).map(|(range, _)| range);
            let hit = hit.filter(|range| span.start <= range.start && range.end <= span.end);
            next += usize::from(hit.is_some());
            for runs in units(text, span, hit.map(|range| (range, next - 1)), width) {
                let taken: usize = runs.iter().map(|run| wide(&run.text)).sum();
                if !line.is_empty() && used + 1 + taken > room {
                    lines.push(std::mem::take(&mut line));
                    used = 0;
                }
                if !line.is_empty() {
                    line.push(plain(" "));
                    used += 1;
                }
                line.extend(runs);
                used += taken;
            }
        }
        lines.push(line);
        from += said.len() + 1;
    }
    let pressed = found.into_iter().map(|(_, pressed)| pressed).collect();
    (lines, pressed)
}

/// A run of plain text.
fn plain(text: &str) -> Run {
    Run {
        text: text.to_owned(),
        pressed: None,
    }
}

/// What of the word of `text` at `span` stays on one line each: the parts of
/// a plain one, the whole of one enter acts on at `hit`.
fn units(
    text: &str,
    span: Range<usize>,
    hit: Option<(&Range<usize>, usize)>,
    width: u16,
) -> Vec<Vec<Run>> {
    match hit {
        None => (cut(&text[span], usize::from(width)))
            .map(|part| vec![plain(part)])
            .collect(),
        Some(hit) => vec![word_runs(text, span, hit, width)],
    }
}

/// `word` in parts no wider than `room`, each as much of it as fits: the
/// whole of most words. A letter wider than that is a part by itself.
fn cut(word: &str, room: usize) -> impl Iterator<Item = &str> {
    let mut rest = word;
    std::iter::from_fn(move || {
        let letter = rest.chars().next()?.len_utf8();
        let (part, left) = rest.split_at(fitting(rest, room).len().max(letter));
        rest = left;
        Some(part)
    })
}

/// The word of `text` at `span` as runs around what of it enter acts on,
/// `range` being where that stands in `text` and `which` of the
/// description's it is. A word wider than `width` is one run, cut to it.
fn word_runs(
    text: &str,
    span: Range<usize>,
    (range, which): (&Range<usize>, usize),
    width: u16,
) -> Vec<Run> {
    let pressed = Some(which);
    let word = &text[span.clone()];
    if wide(word) > usize::from(width) {
        let text = truncate(word, width);
        return vec![Run { text, pressed }];
    }
    vec![
        plain(&text[span.start..range.start]),
        Run {
            text: text[range.clone()].to_owned(),
            pressed,
        },
        plain(&text[range.end..span.end]),
    ]
}

/// Where `text` holds something to press: every web address, and with
/// `length`, the length of the song, every time written as `m:ss` or
/// `h:mm:ss` that falls within it.
fn pressable(text: &str, length: Option<Duration>) -> Vec<(Range<usize>, Pressed)> {
    words(text)
        .filter_map(|(at, word)| {
            // The address starts at the first scheme in the word,
            // whichever that is, so one that carries another address
            // inside it stays whole.
            let found = SCHEMES
                .iter()
                .filter_map(|scheme| Some((scheme, word.find(scheme)?)))
                .min_by_key(|(_, start)| *start);
            if let Some((scheme, start)) = found {
                let address = bare(&word[start..]);
                return (address.len() > scheme.len()).then(|| {
                    let from = at + start;
                    let link = Pressed::Link(address.to_owned());
                    (from..from + address.len(), link)
                });
            }
            let time = word.trim_matches(|letter: char| !letter.is_ascii_digit());
            let from = at + word.find(time)?;
            // A time stands alone, in brackets or before punctuation at
            // the most, never as part of a word.
            let letters = word.chars().filter(|letter| letter.is_alphanumeric());
            if letters.count() != time.chars().filter(char::is_ascii_digit).count() {
                return None;
            }
            let moment = moment(time)?;
            (moment < length?).then(|| (from..from + time.len(), Pressed::Moment(moment)))
        })
        .collect()
}

/// The words of `text` with where each starts in it.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut read = 0;
    std::iter::from_fn(move || {
        let rest = &text[read..];
        let start = rest.find(|letter: char| !letter.is_whitespace())?;
        let word = &rest[start..];
        let word = &word[..word.find(char::is_whitespace).unwrap_or(word.len())];
        let at = read + start;
        read = at + word.len();
        Some((at, word))
    })
}

/// The moment `time` names as `m:ss`, `mm:ss` or `h:mm:ss`, or `None` for
/// anything else.
fn moment(time: &str) -> Option<Duration> {
    let parts: Vec<&str> = time.split(':').collect();
    let (first, rest) = parts.split_first()?;
    // What is no number fails to be read as one below.
    if !(1..=2).contains(&first.len()) || !matches!(rest.len(), 1 | 2) {
        return None;
    }
    let mut seconds = first.parse::<u64>().ok()?;
    for part in rest {
        seconds = seconds * 60 + sixtieth(part)?;
    }
    Some(Duration::from_secs(seconds))
}

/// The minutes or seconds `part` writes, as a time does after its first
/// part: in two digits, under sixty.
fn sixtieth(part: &str) -> Option<u64> {
    let two = part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit());
    part.parse::<u64>().ok().filter(|count| two && *count < 60)
}

/// An address without what closes a sentence or a bracket around it,
/// which is not part of it. A bracket the address opened itself is.
fn bare(mut address: &str) -> &str {
    // How many brackets the address closes without having opened them.
    let unopened = |open: char, close: char| {
        let closed = address.matches(close).count();
        closed.saturating_sub(address.matches(open).count())
    };
    let (mut round, mut square) = (unopened('(', ')'), unopened('[', ']'));
    while let Some(last) = address.chars().next_back() {
        let closes = match last {
            ')' => taken(&mut round),
            ']' => taken(&mut square),
            _ => matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\''),
        };
        if !closes {
            break;
        }
        address = &address[..address.len() - last.len_utf8()];
    }
    address
}

/// Whether one of the `left` brackets an address closed without opening
/// is still to take off its end, which takes it.
fn taken(left: &mut usize) -> bool {
    let any = *left > 0;
    *left = left.saturating_sub(1);
    any
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_moments_within_the_song_are_pressable() {
        let text = "Intro (0:00), drop at 1:23. Buy: https://example.com/a?b=1). 9:99 and 7:00";
        // A bracket the address opened itself stays part of it.
        assert_eq!(
            bare("https://example.com/a_(live)."),
            "https://example.com/a_(live)"
        );
        assert_eq!(bare("https://example.com/[a]]"), "https://example.com/[a]");
        let found = pressable(text, Some(Duration::from_secs(240)));
        let pressed: Vec<(&str, Pressed)> = found
            .into_iter()
            .map(|(range, pressed)| (&text[range], pressed))
            .collect();
        assert_eq!(
            pressed,
            [
                ("0:00", Pressed::Moment(Duration::ZERO)),
                ("1:23", Pressed::Moment(Duration::from_secs(83))),
                (
                    "https://example.com/a?b=1",
                    Pressed::Link("https://example.com/a?b=1".to_owned())
                ),
            ]
        );
    }

    #[test]
    fn an_address_that_carries_another_stays_whole_and_a_bare_scheme_is_none() {
        let text = "http://example.com/?next=https://example.org/a";
        let found = pressable(text, None);
        assert_eq!(found, [(0..text.len(), Pressed::Link(text.to_owned()))]);
        assert!(pressable("see https:// and http://.", None).is_empty());
    }

    #[test]
    fn a_time_is_only_a_moment_where_the_song_plays_from_one() {
        assert!(pressable("at 1:23", None).is_empty());
        let hour = Some(Duration::from_secs(3600));
        assert!(pressable("v1:23 and 12:30pm", hour).is_empty());
        // Hours count, a third part past them or a minute of three
        // digits does not, nor seconds without their two digits.
        let moments = |text: &str| {
            let found = pressable(text, Some(Duration::from_secs(36_000)));
            let seconds = |(_, pressed)| match pressed {
                Pressed::Moment(at) => at.as_secs(),
                Pressed::Link(_) => u64::MAX,
            };
            found.into_iter().map(seconds).collect::<Vec<_>>()
        };
        assert_eq!(
            moments("1:02:03 59:59 0:5 123:00 1:2:3:4 0:00:00:30 0:75 1:+5 :30 1:"),
            [3723, 3599]
        );
        // The song's own length is past its last moment.
        assert_eq!(moments("9:59:59 10:00:00"), [35_999]);
    }

    /// The lines as text, what enter acts on between brackets.
    fn drawn(lines: &[Vec<Run>]) -> Vec<String> {
        let run = |run: &Run| match run.pressed {
            Some(n) => format!("[{n}:{}]", run.text),
            None => run.text.clone(),
        };
        lines
            .iter()
            .map(|line| line.iter().map(run).collect())
            .collect()
    }

    #[test]
    fn a_description_is_laid_on_lines_of_whole_words_with_what_is_pressed_marked() {
        let text = "Intro (0:00), then the drop.\n\nBuy at https://example.com/shop now";
        let (lines, pressed) = laid(text, Some(Duration::from_secs(60)), 20);
        assert_eq!(
            drawn(&lines),
            [
                "Intro ([0:0:00]), then",
                "the drop.",
                "",
                "Buy at",
                "[1:https://example.com…]",
                "now",
            ]
        );
        assert_eq!(
            pressed,
            [
                Pressed::Moment(Duration::ZERO),
                Pressed::Link("https://example.com/shop".into())
            ]
        );
        // A line filled to its last column takes the word that fits it
        // exactly, and no line is wider than asked.
        let (lines, _) = laid("ab cd efg h", None, 5);
        assert_eq!(drawn(&lines), ["ab cd", "efg h"]);
        let (lines, _) = laid("abc de", None, 5);
        assert_eq!(drawn(&lines), ["abc", "de"]);
        // Runs of blanks are one, and those at a line's ends none.
        let (lines, _) = laid("  a   b  ", None, 5);
        assert_eq!(drawn(&lines), ["a b"]);
    }

    #[test]
    fn a_sentence_without_blanks_goes_on_over_lines_its_letters_two_columns_wide() {
        let (lines, _) = laid("夜に駆ける新曲です new", None, 7);
        assert_eq!(drawn(&lines), ["夜に駆", "ける新", "曲です", "new"]);
        let (lines, _) = laid("新曲 new", None, 8);
        assert_eq!(drawn(&lines), ["新曲 new"]);
        // No room for one of its letters: each is a line still.
        let (lines, _) = laid("夜に", None, 1);
        assert_eq!(drawn(&lines), ["夜", "に"]);
        // An address after it is cut with it, and still opens whole.
        let (lines, pressed) = laid("詳細https://example.com/shop", None, 10);
        assert_eq!(drawn(&lines), ["[0:詳細https…]"]);
        assert_eq!(pressed, [Pressed::Link("https://example.com/shop".into())]);
    }
}
