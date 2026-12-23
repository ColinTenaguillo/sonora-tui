//! What the filter box matches.
//!
//! Typed without accents, as most people type: "yame" has to find Yamê and
//! "angele" Angèle, and a filter that needed the accent found nothing on
//! half of a French library. Case is folded the same way, and the words of
//! the needle may come in any order and land in any field -- "kendrick
//! good" finds the album by its artist and its title together. Symbols
//! standing in for letters are read as the letter: "asap" finds A$AP Mob,
//! "kesha" Ke$ha -- no fuzzy matcher does that, since `$` is not `s` to
//! one, and it is what someone typing the name means.

#[cfg(test)]
thread_local! {
    /// How many texts this thread has folded: a list folds its rows on
    /// every frame, and the tests count what one pass over it costs.
    pub(super) static FOLDED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Lowercase, accents taken off.
///
/// A table rather than a normalisation crate: the letters that turn up in
/// artist and track names are the Latin ones, and a dependency to unfold
/// the rest of Unicode buys nothing here.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    fold_into(&mut out, s);
    out
}

/// `s` folded onto the end of `out`.
fn fold_into(out: &mut String, s: &str) {
    #[cfg(test)]
    {
        FOLDED.set(FOLDED.get() + 1);
    }
    for c in s.chars() {
        // What most names are made of. A list folds its rows on every frame,
        // and a filter over them takes less than half the time when these are
        // not looked up in the table.
        if c.is_ascii_alphanumeric() || c == ' ' {
            out.push(c.to_ascii_lowercase());
        } else {
            fold_letter(out, c);
        }
    }
}

/// One character of a name, folded onto the end of `out`.
fn fold_letter(out: &mut String, c: char) {
    for c in c.to_lowercase() {
        match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'ạ'..='ặ' => {
                out.push('a')
            }
            'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => out.push('c'),
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' | 'ĕ' | 'ẹ'..='ệ' => {
                out.push('e')
            }
            'ğ' | 'ģ' | 'ġ' | 'ĝ' => out.push('g'),
            'ħ' | 'ĥ' => out.push('h'),
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' | 'ĩ' | 'ĭ' | 'į' | 'ỉ'..='ị' => {
                out.push('i')
            }
            'ĵ' => out.push('j'),
            'ķ' => out.push('k'),
            'ñ' | 'ń' | 'ň' | 'ņ' => out.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' | 'ŏ' | 'ơ' | 'ọ'..='ợ' => {
                out.push('o')
            }
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ũ' | 'ŭ' | 'ų' | 'ư' | 'ụ'..='ự' => {
                out.push('u')
            }
            'ŵ' => out.push('w'),
            'ý' | 'ÿ' | 'ŷ' | 'ỳ'..='ỹ' => out.push('y'),
            'š' | 'ś' | 'ş' | 'ŝ' | 'ș' => out.push('s'),
            'ž' | 'ź' | 'ż' => out.push('z'),
            'ł' | 'ĺ' | 'ļ' | 'ľ' | 'ŀ' => out.push('l'),
            'đ' | 'ď' | 'ð' => out.push('d'),
            'ť' | 'ţ' | 'ț' | 'ŧ' => out.push('t'),
            'ř' | 'ŕ' | 'ŗ' => out.push('r'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'þ' => out.push_str("th"),
            // Symbols that stand for a letter in a name.
            '$' => out.push('s'),
            '€' => out.push('e'),
            '£' => out.push('l'),
            '¥' => out.push('y'),
            '@' => out.push('a'),
            // An accent on its own: some names are stored with each after
            // its letter, and İ in lower case is an i and its dot.
            '\u{300}'..='\u{36f}' => {}
            _ => out.push(c),
        }
    }
}

/// How well `needle` finds something in `fields`: `Some(0)` when every
/// word of it is somewhere in them, `Some(1)` when every word is only a
/// subsequence -- "kdl" for Kendrick Lamar -- and `None` when a word is
/// neither. Lower is better, so a list sorted by it keeps the real hits
/// above the ones the subsequence lets through.
///
/// Folded as [`fold`] folds; the words may come in any order and land in
/// different fields. An empty needle matches everything at the best rank,
/// which is the filter box before anything is typed.
pub fn rank(needle: &str, fields: &[&str]) -> Option<u8> {
    let needle = fold(needle);
    let words: Vec<&str> = needle.split_whitespace().collect();
    rank_words(&words, fields, &mut String::new())
}

/// [`rank`] for the `words` of a needle folded already. The fields are
/// folded into `hay`, whose room the next item of a list takes over.
fn rank_words(words: &[&str], fields: &[&str], hay: &mut String) -> Option<u8> {
    hay.clear();
    for field in fields {
        fold_into(hay, field);
        hay.push(' ');
    }
    let mut worst = 0;
    for w in words {
        if hay.contains(w) {
            continue;
        }
        if is_subsequence(w, hay) {
            worst = 1;
        } else {
            return None;
        }
    }
    Some(worst)
}

/// Whether the characters of `word` appear in `hay` in order, with anything
/// between them.
fn is_subsequence(word: &str, hay: &str) -> bool {
    let mut wanted = word.chars();
    let mut next = wanted.next();
    for c in hay.chars() {
        if next == Some(c) {
            next = wanted.next();
        }
    }
    next.is_none()
}

/// Keep, in order of rank then of `items`, those an item's fields match.
///
/// One sort for the filter boxes and the lists `P` and `f` search, so a
/// subsequence hit sits below a real one everywhere. Every list goes
/// through here on every frame, so the needle is folded once for all of
/// `items`, and none is read for an empty one, which keeps them all.
pub fn ranked<'a, T>(
    items: impl Iterator<Item = (usize, &'a T)>,
    needle: &str,
    fields: impl Fn(&T) -> Vec<&str>,
) -> Vec<(usize, &'a T)> {
    let needle = fold(needle);
    let words: Vec<&str> = needle.split_whitespace().collect();
    if words.is_empty() {
        return items.collect();
    }
    let mut hay = String::new();
    let mut kept: Vec<(u8, usize, &T)> = items
        .filter_map(|(i, item)| rank_words(&words, &fields(item), &mut hay).map(|r| (r, i, item)))
        .collect();
    kept.sort_by_key(|(r, i, _)| (*r, *i));
    kept.into_iter().map(|(_, i, item)| (i, item)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `needle` finds something in `fields`.
    fn matches(needle: &str, fields: &[&str]) -> bool {
        rank(needle, fields).is_some()
    }

    #[test]
    fn accents_and_case_do_not_matter_either_way() {
        // The reported case: typing "yame" found nothing.
        assert!(matches("yame", &["Yamê"]));
        assert!(matches("Yamê", &["yame"]), "and the other way about");
        assert!(matches("ANGELE", &["Angèle", "Bruxelles je t'aime"]));
        assert!(matches("strasse", &["Straße"]));
        assert!(!matches("xyz", &["Yamê"]));
        // Letters the table once left out, so nothing was found; the last
        // two, whose accent is a character of its own, as a subsequence only.
        for (typed, name) in [
            ("dogan", "Doğan"),
            ("ionut", "Ionuț"),
            ("dadi", "Daði"),
            ("theyr", "Þeyr"),
            ("son tung", "Sơn Tùng"),
            ("vu", "Vũ"),
            ("istanbul", "İstanbul"),
            ("bjork", "Bjo\u{308}rk"),
        ] {
            assert_eq!(rank(typed, &[name]), Some(0), "{typed}");
        }
    }

    #[test]
    fn each_accented_letter_up_to_latin_extended_a_and_in_vietnamese_is_read_as_its_plain_one() {
        for (plain, accented) in [
            ("a", "àáâãäåāăąạảấầẩẫậắằẳẵặ"),
            ("c", "çćĉċč"),
            ("d", "ďđð"),
            ("e", "èéêëēĕėęěẹẻẽếềểễệ"),
            ("g", "ĝğġģ"),
            ("h", "ĥħ"),
            ("i", "ìíîïĩīĭįıỉị"),
            ("j", "ĵ"),
            ("k", "ķ"),
            ("l", "ĺļľŀł"),
            ("n", "ñńņň"),
            ("o", "òóôõöøōŏőơọỏốồổỗộớờởỡợ"),
            ("r", "ŕŗř"),
            ("s", "śŝşšș"),
            ("t", "ţťŧț"),
            ("u", "ùúûüũūŭůűųưụủứừửữự"),
            ("w", "ŵ"),
            ("y", "ýÿŷỳỵỷỹ"),
            ("z", "źżž"),
        ] {
            for letter in accented.chars() {
                assert_eq!(fold(&letter.to_string()), plain, "{letter}");
            }
        }
    }

    #[test]
    fn a_symbol_standing_for_a_letter_is_that_letter() {
        assert!(matches("asap", &["A$AP Mob"]));
        assert!(matches("kesha", &["Ke$ha"]));
        assert!(
            matches("a$ap", &["A$AP Mob"]),
            "typed as written still finds it"
        );
        assert_eq!(
            rank("aap", &["A$AP Mob"]),
            Some(1),
            "without it, only a subsequence"
        );
    }

    #[test]
    fn the_words_land_anywhere_in_any_order() {
        let fields = ["good kid, m.A.A.d city", "Kendrick Lamar", ""];
        assert!(matches("kendrick good", &fields), "artist then title");
        assert!(matches("good kendrick", &fields), "title then artist");
        assert!(matches("m.a.a.d", &fields), "punctuation is kept as typed");
        assert!(!matches("kendrick bad", &fields), "every word has to land");
    }

    #[test]
    fn a_subsequence_is_found_but_ranked_below_a_real_hit() {
        assert_eq!(
            rank("kdl", &["Kendrick Lamar"]),
            Some(1),
            "k..d..l, in order"
        );
        assert_eq!(rank("kendrick", &["Kendrick Lamar"]), Some(0));
        assert_eq!(
            rank("ldk", &["Kendrick Lamar"]),
            None,
            "out of order is not it"
        );
        // Every word decides on its own; the worst of them is the rank.
        assert_eq!(rank("kendrick lmr", &["Kendrick Lamar"]), Some(1));

        let names = ["Lana Del Rey", "Kendrick Lamar", "Kid Cudi"];
        let kept = ranked(names.iter().enumerate(), "kdl", |n| vec![n]);
        let order: Vec<&str> = kept.iter().map(|(_, n)| **n).collect();
        assert_eq!(
            order,
            ["Kendrick Lamar"],
            "Kid Cudi has a k and a d but no l: gone"
        );

        // And a real hit comes first however far down the list it sits.
        let names = ["Kadl", "Kendrick Lamar", "kdl"];
        let kept = ranked(names.iter().enumerate(), "kdl", |n| vec![n]);
        let order: Vec<&str> = kept.iter().map(|(_, n)| **n).collect();
        assert_eq!(order, ["kdl", "Kadl", "Kendrick Lamar"]);
    }

    #[test]
    fn the_typed_text_is_folded_once_for_the_whole_list() {
        // It used to be folded anew for each row, on every frame.
        let names: Vec<String> = (0..100)
            .map(|i| match i % 2 {
                0 => format!("Kendrick Lamar {i}"),
                _ => format!("Kid Cudi {i}"),
            })
            .collect();
        FOLDED.set(0);
        let kept = ranked(names.iter().enumerate(), "kdl", |n| vec![n]);
        assert_eq!(FOLDED.get(), names.len() + 1);
        let kept: Vec<usize> = kept.into_iter().map(|(i, _)| i).collect();
        let kendricks: Vec<usize> = (0..100).step_by(2).collect();
        assert_eq!(kept, kendricks, "in the order they came");
    }

    #[test]
    fn with_nothing_typed_no_row_is_read() {
        let names = ["b", "a", "c"];
        let read = std::cell::Cell::new(0);
        let kept = ranked(names.iter().enumerate(), "  ", |n| {
            read.set(read.get() + 1);
            vec![n]
        });
        assert_eq!(read.get(), 0);
        assert_eq!(kept, [(0, &"b"), (1, &"a"), (2, &"c")]);
    }

    #[test]
    fn nothing_typed_matches_everything() {
        assert!(matches("", &["anything"]));
        assert!(matches("   ", &["anything"]));
    }
}
