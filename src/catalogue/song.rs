//! A song's page read out of what its service says of the song, its
//! credits, its album and its artist, by the rules Sonora's song page
//! follows.

use music::{AlbumDetail, ArtistProfile, ArtistRef, Credit, CreditSection, ItemId};

use crate::library::{AboutArtist, CreditGroup, CreditRow, Day, Position, SongPage};

/// The page of `song`, with what its album lists of it filling in what
/// the song was read without.
pub(super) fn song_page(
    mut song: music::Track,
    credits: &[Credit],
    album: Option<&AlbumDetail>,
    artist: Option<ArtistProfile>,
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
        released: released.map(|date| {
            let (year, month, day) = date.parts();
            Day { year, month, day }
        }),
        plays: listed.or(song.meta.playcount),
        position: (song.track_number != 0).then_some(Position {
            disc: song.disc_number,
            track: song.track_number,
        }),
        label: header
            .and_then(|album| album.label_name())
            .map(str::to_owned),
        popularity: (song.popularity > 0).then_some(song.popularity),
        album_artist: Some(song.album_artist.to_string())
            .filter(|named| !named.is_empty() && **named != *song.artists),
        genres: song.genres.clone(),
        tempo: song.meta.bpm.map(|bpm| bpm.round() as u32),
        tags: song.meta.tags.clone(),
        moods: song.meta.moods.clone(),
        languages: song.meta.languages.clone(),
        credits: credit_rows(&song.artist_refs, credits),
        artist: artist.map(|artist| AboutArtist {
            name: artist.name,
            biography: artist.biography,
        }),
        copyright: header
            .and_then(|album| album.copyright_lines().first().copied())
            .map(signed),
        track: super::session::track(song),
    }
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
/// as Sonora's song page takes it: its number, or its place, the kinds of
/// song it is, and who the album is credited to. Gives the plays the
/// album counts of it, where it counts them.
fn fill_in(song: &mut music::Track, album: &AlbumDetail) -> Option<u64> {
    let found = album
        .tracks
        .iter()
        .enumerate()
        .find(|(_, listed)| listed.id == song.id);
    let (place, listed) = found?;
    if song.track_number == 0 {
        song.track_number = match listed.track_number {
            0 => place as u32 + 1,
            number => number,
        };
        song.disc_number = song.disc_number.max(listed.disc_number);
    }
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

/// The credits, one row per person and group, the song's own artists
/// leading the performers whether the service credits them or not, and
/// linked to their pages where the service names them without one.
fn credit_rows(artists: &[ArtistRef], credits: &[Credit]) -> Vec<CreditRow> {
    let mut rows = joined(credits);
    for row in rows.iter_mut().filter(|row| row.artist.is_none()) {
        let named = artists
            .iter()
            .find(|artist| artist.name.eq_ignore_ascii_case(&row.name));
        row.artist = named.and_then(page).map(ToString::to_string);
    }
    let role = match rows.is_empty() {
        true => "Performed by",
        false => "Main artist",
    };
    let credited = |artist: &ArtistRef| {
        rows.iter().any(|row| {
            row.group == CreditGroup::Performance
                && match (&row.artist, page(artist)) {
                    (Some(row), Some(id)) => *row == id.to_string(),
                    _ => row.name.eq_ignore_ascii_case(&artist.name),
                }
        })
    };
    let missing: Vec<CreditRow> = artists
        .iter()
        .filter(|artist| !credited(artist))
        .map(|artist| CreditRow {
            group: CreditGroup::Performance,
            name: artist.name.clone(),
            roles: role.to_owned(),
            artist: page(artist).map(ToString::to_string),
        })
        .collect();
    rows.splice(0..0, missing);
    rows
}

/// The page of a credited artist: a video channel has none to open.
fn page(artist: &ArtistRef) -> Option<&ItemId> {
    artist.id.as_ref().filter(|_| !artist.channel)
}

/// Someone credited, as the credits are joined: their group, name and
/// page, and every role they were credited with in it.
type Person<'a> = (CreditSection, &'a str, Option<&'a ItemId>, Vec<&'a str>);

/// The credits a service lists once per role joined into one row per
/// person and group: groups in the order the page lists them, people in
/// the order the service first names them.
fn joined(credits: &[Credit]) -> Vec<CreditRow> {
    let mut people: Vec<Person> = Vec::new();
    for credit in credits {
        match people.iter_mut().find(|person| is(person, credit)) {
            Some((_, _, id, roles)) => {
                *id = id.or(credit.id.as_ref());
                roles.push(&credit.role);
            }
            None => people.push((
                credit.section(),
                &credit.name,
                credit.id.as_ref(),
                vec![&credit.role],
            )),
        }
    }
    people.sort_by_key(|(section, ..)| *section);
    let row = |(section, name, id, roles): Person| CreditRow {
        group: group(section),
        name: name.to_owned(),
        roles: roles_shown(roles),
        artist: id.map(ToString::to_string),
    };
    people.into_iter().map(row).collect()
}

/// Whether `credit` names `person`, in the same group: two people of one
/// name stay apart where the service tells them apart by id.
fn is((section, name, id, _): &Person, credit: &Credit) -> bool {
    *section == credit.section()
        && name.eq_ignore_ascii_case(&credit.name)
        && match (*id, credit.id.as_ref()) {
            (Some(known), Some(new)) => known == new,
            _ => true,
        }
}

/// The roles as the page names them: one given twice, or spelt two ways as
/// `Mixer` and `Mixing engineer`, shows once, and a label's empty one not
/// at all.
fn roles_shown(roles: Vec<&str>) -> String {
    let mut shown: Vec<&str> = Vec::new();
    let named = roles.into_iter().filter(|role| !role.is_empty());
    for label in named.map(role_name) {
        if !shown.contains(&label) {
            shown.push(label);
        }
    }
    shown.join(", ")
}

fn group(section: CreditSection) -> CreditGroup {
    match section {
        CreditSection::Performance => CreditGroup::Performance,
        CreditSection::Writing => CreditGroup::Writing,
        CreditSection::Production => CreditGroup::Production,
        CreditSection::Source => CreditGroup::Source,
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

    fn row(group: CreditGroup, name: &str, roles: &str, artist: Option<&str>) -> CreditRow {
        CreditRow {
            group,
            name: name.into(),
            roles: roles.into(),
            artist: artist.map(str::to_owned),
        }
    }

    #[test]
    fn credits_are_joined_per_person_and_group_the_song_s_own_artists_leading() {
        use CreditGroup::*;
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
            label,
            credit("Columbia", "Label", None),
        ];
        let page = song_page(song(), &credits, None, None);
        assert_eq!(
            page.credits,
            [
                row(Performance, "Miles Davis", "Main artist", Some("ar-1")),
                row(Performance, "Bill Evans", "Piano", Some("ar-2")),
                // The id a later credit gives is the row's, and a role
                // Sonora knows is written its way.
                row(Writing, "Bill Evans", "Composer, Lyricist", Some("ar-2")),
                // Two spellings of one role show once.
                row(Production, "Teo Macero", "Producer, Mixing engineer", None),
                row(Source, "Columbia", "Label", None),
            ]
        );
    }

    #[test]
    fn a_song_without_credits_names_its_artists_as_performing_it() {
        let page = song_page(song(), &[], None, None);
        let performed = |name, artist| row(CreditGroup::Performance, name, "Performed by", artist);
        assert_eq!(page.credits, [performed("Miles Davis", Some("ar-1"))]);
        // A video channel credited, as YouTube credits a fan upload, has no
        // page to open.
        let upload = music::Track {
            artist_refs: Arc::from([ArtistRef {
                name: "fan123".into(),
                id: Some(ItemId::provider("UC-fan")),
                channel: true,
            }]),
            ..song()
        };
        let page = song_page(upload.clone(), &[], None, None);
        assert_eq!(page.credits, [performed("fan123", None)]);
        // Credited by the service under that name, it is not named twice.
        let page = song_page(upload, &[credit("fan123", "Performer", None)], None, None);
        let credited = row(CreditGroup::Performance, "fan123", "Performer", None);
        assert_eq!(page.credits, [credited]);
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
        let page = song_page(song(), &credits, None, None);
        assert_eq!(
            page.credits,
            [
                // Already among the performers, the artist is not added again.
                row(
                    CreditGroup::Performance,
                    "MILES DAVIS",
                    "Trumpet",
                    Some("ar-1")
                ),
                row(
                    CreditGroup::Performance,
                    "Someone",
                    "Theremin wrangler",
                    None
                ),
                row(
                    CreditGroup::Production,
                    "John Smith",
                    "Engineer",
                    Some("js-1")
                ),
                row(
                    CreditGroup::Production,
                    "John Smith",
                    "Engineer",
                    Some("js-2")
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
        let page = song_page(credited, &[], Some(&album), None);
        assert_eq!(
            page.album_artist.as_deref(),
            Some("Various Artists"),
            "its own"
        );
        let page = song_page(listed, &[], Some(&album), None);
        assert_eq!(page.album.as_deref(), Some("Kind of Blue (Legacy Edition)"));
        // Its place on the album, as the album numbers none, on the later
        // of the two discs.
        assert_eq!(page.position, Some(Position { disc: 2, track: 2 }));
        assert_eq!(page.plays, Some(1_234_567));
        // The song's own genres stand, what it lacks the album gives.
        assert_eq!(page.genres, ["Jazz"]);
        assert_eq!(
            (page.tags, page.moods),
            (vec!["modal".into()], vec!["cool".into()])
        );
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
            song_page(song, &[], album, None).track.cover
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
        let page = song_page(song(), &[], Some(&same), None);
        assert_eq!((page.album_artist, page.label), (None, None));
        assert_eq!(
            page.copyright.as_deref(),
            Some("℗ 1959 Columbia"),
            "one sign"
        );
        let other = album("Various Artists", "", "© 1959 Columbia");
        let page = song_page(song(), &[], Some(&other), None);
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
        let page = song_page(bare, &[], None, None);
        assert_eq!((page.album, page.album_artist), (None, None), "blank names");
        assert_eq!(page.position, None, "numbered 0");
        assert_eq!(
            (page.plays, page.popularity, page.tempo),
            (None, None, None)
        );
        assert_eq!(
            (page.label, page.copyright, page.artist),
            (None, None, None)
        );
        let year = Day {
            year: 1959,
            month: None,
            day: None,
        };
        assert_eq!(page.released, Some(year));
        let mut known = music::Track {
            popularity: 1,
            track_number: 4,
            ..song()
        };
        known.meta.edit(|meta| {
            meta.playcount = Some(42);
            meta.languages = vec!["en".into()];
        });
        let artist = ArtistProfile {
            name: "Miles Davis".into(),
            biography: Some("Born in Alton.".into()),
            ..Default::default()
        };
        let page = song_page(known, &[], None, Some(artist));
        assert_eq!(
            page.album.as_deref(),
            Some("Kind of Blue"),
            "the song's own"
        );
        assert_eq!(page.popularity, Some(1), "the least popular, still told");
        assert_eq!((page.plays, page.languages), (Some(42), vec!["en".into()]));
        assert_eq!(page.position, Some(Position { disc: 0, track: 4 }));
        let about = AboutArtist {
            name: "Miles Davis".into(),
            biography: Some("Born in Alton.".into()),
        };
        assert_eq!(page.artist, Some(about));
    }
}
