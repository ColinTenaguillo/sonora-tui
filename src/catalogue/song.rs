//! A song's page read out of what its service says of the song, its
//! credits and its album, by the rules Sonora's song page follows.

use music::{AlbumDetail, ArtistRef, Credit, CreditSection, ItemId};

use crate::library::{AboutAlbum, Audience, CreditGroup, Day, Fan, Liker, Person, Place, SongPage};

/// The page of `song`, with what its album lists of it filling in what
/// the song was read without.
pub(super) fn song_page(
    mut song: music::Track,
    credits: &[Credit],
    album: Option<&AlbumDetail>,
) -> SongPage {
    let listed = album.and_then(|album| fill_in(&mut song, album));
    let header = album.map(|album| &album.album);
    if song.album_artist.is_empty() {
        song.album_artist = header.map_or("", |album| &album.artists).into();
    }
    song.cover = cover(&song, header);
    let album_name = header.map_or(&*song.album, |album| &album.name);
    let album_name = [album_name, &song.album]
        .into_iter()
        .find(|n| !n.trim().is_empty());
    let released = song.release_date_with(header.and_then(|album| album.release_date));
    SongPage {
        album: album_name.map(str::to_owned),
        released: released.map(day),
        plays: listed.or(song.meta.playcount),
        place: album.and_then(|album| place(&song, album)),
        label: header
            .and_then(|album| album.label_name())
            .map(str::to_owned),
        album_artist: album_artist(&song),
        chips: chips([&song.genres, &song.meta.moods, &song.meta.tags]),
        tempo: song.meta.bpm.map(|bpm| bpm.round() as u32),
        languages: song.meta.languages.clone(),
        credits: credit_groups(&song.artist_refs, credits),
        copyright: header
            .and_then(|album| album.copyright_lines().first().copied())
            .map(signed),
        track: super::session::track(song),
    }
}

fn day(date: music::ReleaseDate) -> Day {
    let (year, month, day) = date.parts();
    Day { year, month, day }
}

/// What the page of `album` says of it, by the rules of Sonora's: the year
/// alone where the day is not known, and the label behind ℗ where there is
/// no copyright notice. `listed` is how many of its songs came with it.
pub(super) fn about_album(album: &music::Album, listed: usize) -> AboutAlbum {
    let year = || music::ReleaseDate::from_parts(album.year, 0, 0);
    let copyrights = album.copyright_lines();
    AboutAlbum {
        kind: album.release_type.label(),
        artist: album.artists.clone(),
        released: album.release_date.or_else(year).map(day),
        unlisted: (album.track_count as usize).saturating_sub(listed),
        notices: match copyrights.is_empty() {
            true => (album.label_name().iter())
                .map(|label| format!("℗ {label}"))
                .collect(),
            false => copyrights.into_iter().map(signed).collect(),
        },
    }
}

/// Where `song` stands on `album`, or nothing for a song that came out
/// alone or that its album does not list.
fn place(song: &music::Track, album: &AlbumDetail) -> Option<Place> {
    if album.tracks.len() < 2 {
        return None;
    }
    let id = song.id.as_ref()?;
    let at = (album.tracks.iter()).position(|listed| listed.id.as_ref() == Some(id))?;
    let number = |(place, listed): (usize, &music::Track)| match listed.track_number {
        0 => place as u32 + 1,
        number => number,
    };
    Some(Place {
        numbers: album.tracks.iter().enumerate().map(number).collect(),
        tracks: (album.tracks.iter().cloned())
            .map(super::session::track)
            .collect(),
        at,
    })
}

/// Who the album is credited to, worth naming only when the song is by
/// someone else, as on a compilation.
fn album_artist(song: &music::Track) -> Option<String> {
    let own = match song.artist_refs.is_empty() {
        true => song.album_artist == song.artists,
        false => (song.artist_refs.iter()).any(|artist| *artist.name == *song.album_artist),
    };
    (!song.album_artist.is_empty() && !own).then(|| song.album_artist.to_string())
}

/// What kind of song it is, each word once however the lists spell and
/// repeat it.
fn chips(lists: [&Vec<String>; 3]) -> Vec<String> {
    let mut chips: Vec<String> = Vec::new();
    for chip in lists.into_iter().flatten().map(|chip| chip.trim()) {
        let known = chips
            .iter()
            .any(|shown| shown.to_lowercase() == chip.to_lowercase());
        if !chip.is_empty() && !known {
            chips.push(chip.to_owned());
        }
    }
    chips
}

/// The cover the page shows, as Sonora's does: its album's large one, but
/// a file's own embedded art first, as it can differ from its album's,
/// which is only its first track's.
fn cover(song: &music::Track, album: Option<&music::Album>) -> Option<std::sync::Arc<str>> {
    let large = album.and_then(|album| album.cover_large.as_deref().map(Into::into));
    let own = song.cover.clone();
    let local = song.id.as_ref().is_some_and(music::TrackId::is_local)
        || own.as_deref().is_some_and(|art| art.starts_with("file://"));
    match local {
        true => own.or(large),
        false => large.or(own),
    }
}

/// What `album` lists of `song` fills in what the song was read without,
/// as Sonora's song page takes it: the kinds of song it is, and who the
/// album is credited to. Gives the plays the album counts of it, where it
/// counts them.
fn fill_in(song: &mut music::Track, album: &AlbumDetail) -> Option<u64> {
    let listed = album.tracks.iter().find(|listed| listed.id == song.id)?;
    if song.genres.is_empty() {
        song.genres.clone_from(&listed.genres);
    }
    song.meta.edit(|meta| {
        if meta.tags.is_empty() {
            meta.tags.clone_from(&listed.meta.tags);
        }
        if meta.moods.is_empty() {
            meta.moods.clone_from(&listed.meta.moods);
        }
        meta.bpm = meta.bpm.or(listed.meta.bpm);
    });
    if song.album_artist.is_empty() {
        song.album_artist.clone_from(&listed.album_artist);
    }
    listed.meta.playcount
}

/// A copyright notice with its sign, once.
fn signed(line: &str) -> String {
    match line.starts_with(['©', '℗']) {
        true => line.to_owned(),
        false => format!("© {line}"),
    }
}

/// Someone credited, and every role they hold: in one section as
/// `in_sections` reads them, and on the whole song once `whole` has joined
/// the sections.
struct Row {
    /// The section they are first credited in.
    section: CreditSection,
    name: String,
    /// The roles as the page names them, each once.
    roles: Vec<String>,
    artist: Option<String>,
}

/// The credits as the page lists them: everyone once, the song's own
/// artists leading whether the service credits them or not, under what
/// they did on it. Nothing where that is one performer and nothing else
/// they did, which only repeats who the page is headed by.
fn credit_groups(artists: &[ArtistRef], credits: &[Credit]) -> Vec<CreditGroup> {
    let mut rows = in_sections(credits);
    // A service that names its people without ids, as Apple Music and
    // YouTube do, still links the song's own artists to their pages.
    for row in rows.iter_mut().filter(|row| row.artist.is_none()) {
        let named = artists
            .iter()
            .find(|artist| artist.name.eq_ignore_ascii_case(&row.name));
        row.artist = named.and_then(page).map(ToString::to_string);
    }
    let missing = uncredited(artists, &rows);
    rows.splice(0..0, missing);
    // A credit that names no role says what it is by its section alone,
    // and before the rows of one person join, or the section would be
    // lost among their other roles.
    for row in rows.iter_mut().filter(|row| row.roles.is_empty()) {
        row.roles.push(section_name(row.section).to_owned());
    }
    let rows = whole(rows);
    let repeats = matches!(
        rows.as_slice(),
        [row] if row.section == CreditSection::Performance && row.roles.len() <= 1
    );
    match repeats {
        true => Vec::new(),
        false => grouped(rows),
    }
}

/// The song's own artists the service credits with no performance, as
/// rows that say they made it: its main artists, or who it is performed
/// by where the service credits nobody at all.
fn uncredited(artists: &[ArtistRef], rows: &[Row]) -> Vec<Row> {
    let role = match rows.is_empty() {
        true => "Performed by",
        false => "Main artist",
    };
    let credited = |artist: &ArtistRef| {
        rows.iter().any(|row| {
            row.section == CreditSection::Performance
                && match (&row.artist, page(artist)) {
                    (Some(row), Some(id)) => *row == id.to_string(),
                    _ => row.name.eq_ignore_ascii_case(&artist.name),
                }
        })
    };
    artists
        .iter()
        .filter(|artist| !credited(artist))
        .map(|artist| Row {
            section: CreditSection::Performance,
            name: artist.name.clone(),
            roles: vec![role.to_owned()],
            artist: page(artist).map(ToString::to_string),
        })
        .collect()
}

/// The people who did the same on the song together, under it, in the
/// order each set of roles is first met.
fn grouped(rows: Vec<Row>) -> Vec<CreditGroup> {
    let mut groups: Vec<CreditGroup> = Vec::new();
    for row in rows {
        let roles = row.roles.join(", ");
        let person = Person {
            name: row.name,
            artist: row.artist,
        };
        match groups.iter_mut().find(|group| group.roles == roles) {
            Some(group) => group.people.push(person),
            None => groups.push(CreditGroup {
                roles,
                people: vec![person],
            }),
        }
    }
    groups
}

/// What listeners made of a song, from what its service answered: its
/// counts and own label, who of the people followed liked it, and its
/// fans where the service ranks them, each with the page they have where
/// it keeps `accounts`.
pub(super) fn audience(
    notes: music::TrackNotes,
    likers: Vec<music::Contributor>,
    fans: Option<music::Fans>,
    accounts: bool,
) -> Audience {
    // As Sonora links a name to a page: one its service keeps, by an id.
    let page = |who: &music::Contributor| (accounts && !who.id.is_empty()).then(|| who.id.clone());
    let fan = |fan: music::Fan| Fan {
        account: page(&fan.who),
        name: fan.who.name,
        plays: fan.plays,
        verified: fan.verified,
    };
    let liker = |who: music::Contributor| Liker {
        account: page(&who),
        name: who.name,
    };
    let fans = fans.unwrap_or_default();
    let said = |text: Option<String>| {
        let text = text?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    Audience {
        likes: notes.engagement.likes,
        reposts: notes.engagement.reposts,
        comments: notes.engagement.comments,
        description: said(notes.description),
        label: said(notes.label),
        likers: likers.into_iter().map(liker).collect(),
        top_fans: fans.top.into_iter().map(fan).collect(),
        first_fans: fans.first.into_iter().map(fan).collect(),
        first_days: fans.first_days,
    }
}

/// The page of a credited artist: a video channel has none to open.
fn page(artist: &ArtistRef) -> Option<&ItemId> {
    artist.id.as_ref().filter(|_| !artist.channel)
}

/// The credits a service lists once per role joined into one row per
/// person and section: sections in the order the page lists them, people
/// in the order the service first names them. Two people of one name stay
/// apart where the service tells them apart by id.
fn in_sections(credits: &[Credit]) -> Vec<Row> {
    let mut people: Vec<(CreditSection, &str, Option<&ItemId>, Vec<&str>)> = Vec::new();
    for credit in credits {
        let section = credit.section();
        let known = people.iter_mut().find(|(at, name, id, _)| {
            *at == section
                && name.eq_ignore_ascii_case(&credit.name)
                && match (*id, credit.id.as_ref()) {
                    (Some(known), Some(new)) => known == new,
                    _ => true,
                }
        });
        match known {
            Some((_, _, id, roles)) => {
                *id = id.or(credit.id.as_ref());
                roles.push(&credit.role);
            }
            None => people.push((
                section,
                &credit.name,
                credit.id.as_ref(),
                vec![&credit.role],
            )),
        }
    }
    people.sort_by_key(|(section, ..)| *section);
    let row = |(section, name, id, roles): (_, &str, Option<&ItemId>, Vec<&str>)| Row {
        section,
        name: name.to_owned(),
        roles: roles_shown(roles),
        artist: id.map(ToString::to_string),
    };
    people.into_iter().map(row).collect()
}

/// The rows of someone credited in several sections joined into one,
/// which keeps their place in the first and takes the roles of the others
/// after its own.
fn whole(rows: Vec<Row>) -> Vec<Row> {
    let mut joined: Vec<Row> = Vec::with_capacity(rows.len());
    for row in rows {
        let same = joined
            .iter_mut()
            .find(|known| match (&known.artist, &row.artist) {
                (Some(known), Some(new)) => known == new,
                (None, None) => known.name.eq_ignore_ascii_case(&row.name),
                _ => false,
            });
        match same {
            Some(known) => {
                for role in row.roles {
                    if !known.roles.contains(&role) {
                        known.roles.push(role);
                    }
                }
            }
            None => joined.push(row),
        }
    }
    joined
}

/// The roles as the page names them: one given twice, or spelt two ways as
/// `Mixer` and `Mixing engineer`, shows once, and a label's empty one not
/// at all.
fn roles_shown(roles: Vec<&str>) -> Vec<String> {
    let mut shown: Vec<String> = Vec::new();
    let named = roles.into_iter().filter(|role| !role.is_empty());
    for label in named.map(role_name) {
        if !shown.iter().any(|known| known == label) {
            shown.push(label.to_owned());
        }
    }
    shown
}

/// What a section of the credits is called, which is what a credit
/// without a role of its own is said to be.
fn section_name(section: CreditSection) -> &'static str {
    match section {
        CreditSection::Performance => "Performers",
        CreditSection::Writing => "Composition & lyrics",
        CreditSection::Production => "Production & engineering",
        CreditSection::Source => "Sources",
    }
}

/// The roles Sonora names its own way, by how services spell them.
const ROLES: &[(&[&str], &str)] = &[
    (&["main artist", "primary artist"], "Main artist"),
    (&["featured artist"], "Featured artist"),
    (&["performer"], "Performer"),
    (&["remixer"], "Remixer"),
    (&["actor"], "Actor"),
    (&["conductor"], "Conductor"),
    (&["orchestra"], "Orchestra"),
    (&["composer"], "Composer"),
    (&["lyricist"], "Lyricist"),
    (&["writer", "songwriter"], "Writer"),
    (&["arranger"], "Arranger"),
    (&["producer"], "Producer"),
    (&["co-producer", "co producer"], "Co-producer"),
    (&["mixer", "mixing engineer"], "Mixing engineer"),
    (&["mastering engineer"], "Mastering engineer"),
    (&["recording engineer"], "Recording engineer"),
    (&["engineer"], "Engineer"),
    (&["publisher", "music publisher"], "Publisher"),
    (&["assistant engineer"], "Assistant engineer"),
    (&["executive producer"], "Executive producer"),
    (&["vocalist", "vocals", "lead vocalist"], "Vocals"),
    (
        &["background vocalist", "background vocals"],
        "Background vocals",
    ),
    (&["programmer", "programming"], "Programming"),
    (&["soloist"], "Soloist"),
    (&["choir", "chorus"], "Choir"),
    (&["chorus master"], "Chorus master"),
    (&["concert master", "concertmaster"], "Concertmaster"),
];

/// A role as Sonora names it where it knows it, and as the service wrote
/// it otherwise.
fn role_name(role: &str) -> &str {
    let spelt = role.to_ascii_lowercase();
    let known = ROLES
        .iter()
        .find(|(spellings, _)| spellings.contains(&spelt.as_str()));
    known.map_or(role, |(_, name)| name)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use music::{Album, ArtistRef, ItemId, ReleaseDate};

    use super::*;

    fn song() -> music::Track {
        music::Track {
            id: Some("tr-1".into()),
            name: "So What".into(),
            artists: "Miles Davis".into(),
            artist_refs: Arc::from([ArtistRef {
                name: "Miles Davis".into(),
                id: Some(ItemId::provider("ar-1")),
                ..Default::default()
            }]),
            album: "Kind of Blue".into(),
            album_id: Some(ItemId::provider("al-1")),
            ..Default::default()
        }
    }

    fn credit(name: &str, role: &str, id: Option<&str>) -> Credit {
        Credit {
            name: name.into(),
            role: role.into(),
            id: id.map(ItemId::provider),
            section: None,
        }
    }

    /// A group of the credits: its roles, and who holds them with the page
    /// each has.
    fn group(roles: &str, people: &[(&str, Option<&str>)]) -> CreditGroup {
        let person = |(name, artist): &(&str, Option<&str>)| Person {
            name: (*name).into(),
            artist: artist.map(str::to_owned),
        };
        CreditGroup {
            roles: roles.into(),
            people: people.iter().map(person).collect(),
        }
    }

    #[test]
    fn everyone_credited_is_listed_once_under_what_they_did_the_song_s_own_artists_leading() {
        let label = Credit {
            section: Some(CreditSection::Source),
            ..credit("Columbia", "", None)
        };
        let credits = [
            credit("Bill Evans", "Composer", None),
            credit("Bill Evans", "Piano", Some("ar-2")),
            credit("bill evans", "lyricist", Some("ar-2")),
            credit("Teo Macero", "Producer", None),
            credit("Teo Macero", "Mixer", None),
            credit("Teo Macero", "Mixing engineer", None),
            credit("Rudy Van Gelder", "Producer", None),
            credit("Rudy Van Gelder", "Mixing engineer", None),
            label,
        ];
        let page = song_page(song(), &credits, None);
        assert_eq!(
            page.credits,
            [
                group("Main artist", &[("Miles Davis", Some("ar-1"))]),
                // Credited as a performer and as a writer, he is listed
                // once, where he is first, with the id a later credit
                // gives and the roles Sonora knows written its way.
                group("Piano, Composer, Lyricist", &[("Bill Evans", Some("ar-2"))]),
                // Two spellings of one role show once, and two people who
                // did the same stand under it together.
                group(
                    "Producer, Mixing engineer",
                    &[("Teo Macero", None), ("Rudy Van Gelder", None)]
                ),
                // Credited with no role, it is what its section says.
                group("Sources", &[("Columbia", None)]),
            ]
        );
    }

    #[test]
    fn one_performer_and_nothing_else_they_did_is_not_listed_and_several_are() {
        // Only who the page is headed by already.
        assert_eq!(song_page(song(), &[], None).credits, []);
        let performer = [credit("Miles Davis", "Performer", Some("ar-1"))];
        assert_eq!(song_page(song(), &performer, None).credits, []);
        // With two roles there is something to tell.
        let both = [
            credit("Miles Davis", "Performer", Some("ar-1")),
            credit("Miles Davis", "Composer", Some("ar-1")),
        ];
        let told = group("Performer, Composer", &[("Miles Davis", Some("ar-1"))]);
        assert_eq!(song_page(song(), &both, None).credits, [told]);

        // Two artists and no credits: both, as performing it. A video
        // channel credited, as YouTube credits a fan upload, has no page
        // to open.
        let channel = ArtistRef {
            name: "fan123".into(),
            id: Some(ItemId::provider("UC-fan")),
            channel: true,
        };
        let duet = music::Track {
            artist_refs: Arc::from([song().artist_refs[0].clone(), channel]),
            ..song()
        };
        let performed = group(
            "Performed by",
            &[("Miles Davis", Some("ar-1")), ("fan123", None)],
        );
        assert_eq!(song_page(duet.clone(), &[], None).credits, [performed]);
        // Credited by the service under that name, it is not named twice.
        let credited = [credit("fan123", "Performer", None)];
        assert_eq!(
            song_page(duet, &credited, None).credits,
            [
                group("Main artist", &[("Miles Davis", Some("ar-1"))]),
                group("Performer", &[("fan123", None)]),
            ]
        );
    }

    #[test]
    fn a_credit_is_linked_to_the_song_s_artist_of_its_name_and_two_of_one_name_kept_apart() {
        let credits = [
            // Named as the song names its artist, without an id, as Apple
            // Music and YouTube credit.
            credit("MILES DAVIS", "Trumpet", None),
            credit("John Smith", "Engineer", Some("js-1")),
            credit("John Smith", "Engineer", Some("js-2")),
            credit("Someone", "Theremin wrangler", None),
        ];
        let page = song_page(song(), &credits, None);
        assert_eq!(
            page.credits,
            [
                // Already among the performers, the artist is not added again.
                group("Trumpet", &[("MILES DAVIS", Some("ar-1"))]),
                group("Theremin wrangler", &[("Someone", None)]),
                group(
                    "Engineer",
                    &[("John Smith", Some("js-1")), ("John Smith", Some("js-2"))]
                ),
            ]
        );
    }

    #[test]
    fn the_album_fills_in_what_the_song_was_read_without() {
        let listed = music::Track {
            track_number: 0,
            disc_number: 2,
            genres: vec!["Jazz".into()],
            ..song()
        };
        let mut on_album = music::Track {
            track_number: 0,
            disc_number: 1,
            genres: vec!["Bebop".into()],
            album_artist: "The Miles Davis Sextet".into(),
            ..song()
        };
        on_album.meta.edit(|meta| {
            meta.playcount = Some(1_234_567);
            meta.tags = vec!["modal".into()];
            meta.moods = vec!["cool".into()];
            meta.bpm = Some(135.6);
        });
        let other = music::Track {
            id: Some("tr-0".into()),
            ..song()
        };
        let album = AlbumDetail {
            album: Album {
                name: "Kind of Blue (Legacy Edition)".into(),
                artists: "Miles Davis".into(),
                label: "Columbia".into(),
                copyrights: vec!["1959 Columbia Records".into(), "Other".into()],
                release_date: ReleaseDate::from_parts(1959, 8, 17),
                ..Default::default()
            },
            tracks: vec![other, on_album],
            ..Default::default()
        };
        let credited = music::Track {
            album_artist: "Various Artists".into(),
            ..listed.clone()
        };
        let page = song_page(credited, &[], Some(&album));
        assert_eq!(
            page.album_artist.as_deref(),
            Some("Various Artists"),
            "its own"
        );
        let page = song_page(listed, &[], Some(&album));
        assert_eq!(page.album.as_deref(), Some("Kind of Blue (Legacy Edition)"));
        // Its place among the album's songs, numbered as they stand
        // where the album numbers none.
        let place = page.place.expect("on its album");
        assert_eq!((place.at, place.numbers), (1, vec![1, 2]));
        assert_eq!(place.tracks.len(), 2);
        assert_eq!(page.plays, Some(1_234_567));
        // The song's own genres stand, what it lacks the album gives:
        // genres, then moods, then tags.
        assert_eq!(page.chips, ["Jazz", "cool", "modal"]);
        assert_eq!(page.tempo, Some(136));
        assert_eq!(page.album_artist.as_deref(), Some("The Miles Davis Sextet"));
        assert_eq!(page.label.as_deref(), Some("Columbia"));
        assert_eq!(page.copyright.as_deref(), Some("© 1959 Columbia Records"));
        let day = |month, day| Day {
            year: 1959,
            month,
            day,
        };
        assert_eq!(page.released, Some(day(Some(8), Some(17))));
    }

    #[test]
    fn the_page_shows_its_album_s_large_cover_but_a_local_file_s_own_art_first() {
        let album = AlbumDetail {
            album: Album {
                cover_large: Some("https://covers.example/large.jpg".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        let cover = |song: music::Track, album: Option<&AlbumDetail>| {
            song_page(song, &[], album).track.cover
        };
        let with_art = |song: music::Track, art: &str| music::Track {
            cover: Some(art.into()),
            ..song
        };
        let large = Some("https://covers.example/large.jpg".to_string());
        let small = with_art(song(), "https://covers.example/small.jpg");
        assert_eq!(cover(small.clone(), Some(&album)), large);
        // Without an album, the song's own.
        let own = Some("https://covers.example/small.jpg".to_string());
        assert_eq!(cover(small, None), own);
        // A file's embedded art can differ from its album's, told by the
        // song's id or by where its art is.
        let file = music::Track {
            id: Some(music::TrackId::Local("/music/so-what.flac".into())),
            ..with_art(song(), "cover:so-what")
        };
        assert_eq!(cover(file, Some(&album)).as_deref(), Some("cover:so-what"));
        let art = with_art(song(), "file:///music/cover.jpg");
        let embedded = Some("file:///music/cover.jpg".to_string());
        assert_eq!(cover(art, Some(&album)), embedded);
        let bare = music::Track {
            id: Some(music::TrackId::Local("/music/so-what.flac".into())),
            ..song()
        };
        assert_eq!(cover(bare, Some(&album)), large);
    }

    #[test]
    fn what_the_album_says_of_the_song_s_artist_or_label_shows_only_where_it_tells_more() {
        let album = |artists: &str, label: &str, copyright: &str| AlbumDetail {
            album: Album {
                artists: artists.into(),
                label: label.into(),
                copyrights: vec![copyright.into()],
                ..Default::default()
            },
            ..Default::default()
        };
        // Credited to the song's own artists, and with MusicBrainz's
        // placeholder for no label.
        let same = album("Miles Davis", "[no label]", "℗ 1959 Columbia");
        let page = song_page(song(), &[], Some(&same));
        assert_eq!((page.album_artist, page.label), (None, None));
        assert_eq!(
            page.copyright.as_deref(),
            Some("℗ 1959 Columbia"),
            "one sign"
        );
        let other = album("Various Artists", "", "© 1959 Columbia");
        let page = song_page(song(), &[], Some(&other));
        assert_eq!(page.album_artist.as_deref(), Some("Various Artists"));
        // An album that says no name of itself leaves the song's.
        assert_eq!(page.album.as_deref(), Some("Kind of Blue"));
        assert_eq!(page.copyright.as_deref(), Some("© 1959 Columbia"));
    }

    #[test]
    fn a_fact_the_service_did_not_give_is_left_off() {
        let bare = music::Track {
            album: " ".into(),
            release_date: ReleaseDate::from_parts(1959, 0, 0),
            ..song()
        };
        let page = song_page(bare, &[], None);
        assert_eq!((page.album, page.album_artist), (None, None), "blank names");
        assert_eq!((page.plays, page.tempo, page.place), (None, None, None));
        assert_eq!((page.label, page.copyright), (None, None));
        assert!(page.chips.is_empty());
        let year = Day {
            year: 1959,
            month: None,
            day: None,
        };
        assert_eq!(page.released, Some(year));
        let mut known = song();
        known.meta.edit(|meta| {
            meta.playcount = Some(42);
            meta.languages = vec!["en".into()];
        });
        let page = song_page(known, &[], None);
        assert_eq!(
            page.album.as_deref(),
            Some("Kind of Blue"),
            "the song's own"
        );
        assert_eq!((page.plays, page.languages), (Some(42), vec!["en".into()]));
    }

    #[test]
    fn the_kinds_of_song_are_each_said_once_and_an_album_that_lists_it_alone_gives_no_place() {
        let mut tagged = music::Track {
            genres: vec!["Jazz".into(), " ".into()],
            ..song()
        };
        tagged.meta.edit(|meta| {
            meta.moods = vec!["Cool".into(), "jazz".into()];
            meta.tags = vec!["cool ".into(), "modal".into()];
        });
        // A single, or an album that does not list the song.
        let single = AlbumDetail {
            tracks: vec![tagged.clone()],
            ..Default::default()
        };
        let elsewhere = AlbumDetail {
            tracks: vec![
                music::Track {
                    id: Some("tr-8".into()),
                    ..song()
                },
                music::Track {
                    id: Some("tr-9".into()),
                    ..song()
                },
            ],
            ..Default::default()
        };
        let page = song_page(tagged.clone(), &[], Some(&single));
        assert_eq!(page.chips, ["Jazz", "Cool", "modal"]);
        assert_eq!(page.place, None);
        assert_eq!(song_page(tagged, &[], Some(&elsewhere)).place, None);
    }

    #[test]
    fn a_song_without_artists_of_its_own_names_the_album_s_only_when_it_differs() {
        let unlinked = |by: &str| music::Track {
            artist_refs: Arc::from([]),
            album_artist: by.into(),
            ..song()
        };
        let by = |named| song_page(unlinked(named), &[], None).album_artist;
        assert_eq!(by("Miles Davis"), None);
        assert_eq!(by("Various Artists").as_deref(), Some("Various Artists"));
    }
}
