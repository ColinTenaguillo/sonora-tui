//! The history, kept between runs.
//!
//! A track heard yesterday is one the user may want to name today, and a
//! history that starts blank on every launch cannot answer. Plain JSON in
//! the cache directory: small, readable, and nothing to migrate.

use std::borrow::Cow;
use std::path::Path;

use super::covers::{signs_in, CoverKeys};
use crate::domain::Track;

/// A track as the file holds it.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Kept<T> {
    #[serde(flatten)]
    track: T,
    /// Another listener shared the station: it is held to public addresses
    /// for as long as it can be played again, which from a history is in
    /// any later run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    shared: bool,
    /// Another listener picked the cover, which is drawn again as long.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    picked: bool,
}

impl<'a> Kept<Cow<'a, Track>> {
    /// `track` without what signs in to the server its cover is on, for
    /// `keys` to hold: what its `newest` song has is the one to go by.
    pub(super) fn new(track: &'a Track, keys: &CoverKeys, newest: bool) -> Self {
        let cover = track.cover.as_deref().filter(|cover| signs_in(cover));
        let bare = cover.map(|cover| keys.bare(cover, newest));
        let bare = bare.or_else(|| track.unsigned_cover.clone());
        Self {
            shared: station(track).is_some_and(|address| music::stations::is_shared(&address)),
            picked: picked(track).is_some(),
            track: match bare {
                Some(bare) => Cow::Owned(Track {
                    cover: Some(bare),
                    ..track.clone()
                }),
                None => Cow::Borrowed(track),
            },
        }
    }
}

impl Kept<Track> {
    /// The track, what another listener shared or picked of it known for
    /// theirs in this run too, and its cover signed by `keys`.
    pub(super) fn taken_up(mut self, keys: &CoverKeys) -> Track {
        if let Some(address) = station(&self.track).filter(|_| self.shared) {
            music::stations::note_shared(&address);
        }
        if let Some(cover) = self.track.cover.as_deref().filter(|_| self.picked) {
            crate::listening::pick(cover);
        }
        keys.sign(&mut self.track);
        self.track
    }

    /// Leaves what signs in to the server of its cover to `keys`, and says
    /// whether it was there, as earlier versions wrote it.
    pub(super) fn bare(&mut self, keys: &CoverKeys) -> bool {
        let cover = self.track.cover.as_mut().filter(|_| !self.picked);
        let Some(cover) = cover.filter(|cover| signs_in(cover)) else {
            return false;
        };
        *cover = keys.bare(cover, false);
        true
    }
}

/// The address of the cover of `track` where another listener picked it.
fn picked(track: &Track) -> Option<&str> {
    track
        .cover
        .as_deref()
        .filter(|cover| crate::listening::picked(cover))
}

/// The address of the station `track` is, where it is one.
fn station(track: &Track) -> Option<String> {
    let id = music::TrackId::from(track.id.as_str());
    id.station().map(str::to_owned)
}

/// What the file holds, newest first, or nothing when there is no file or
/// it cannot be read. A history that does not load is not worth a dialog.
/// One an earlier version left with sign-ins in it is written again without.
pub fn load_history(path: &Path, keys: &CoverKeys) -> Vec<Track> {
    let mut kept: Vec<Kept<Track>> = load(path).unwrap_or_default();
    if bare(&mut kept, keys) {
        save(path, &kept);
    }
    kept.into_iter().map(|kept| kept.taken_up(keys)).collect()
}

/// Each of `kept` without what signs in to the server of its cover, and
/// whether one had it.
pub(super) fn bare<'a>(
    kept: impl IntoIterator<Item = &'a mut Kept<Track>>,
    keys: &CoverKeys,
) -> bool {
    let each = kept.into_iter().map(|kept| kept.bare(keys));
    each.fold(false, |any, told| any | told)
}

/// What the file at `path` holds, where it is there and can be read.
pub(super) fn load<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text)
        .inspect_err(|e| tracing::warn!("ignoring what {} holds: {e}", path.display()))
        .ok()
}

/// Write the whole history, newest first.
pub fn save_history<'a>(path: &Path, tracks: impl Iterator<Item = &'a Track>, keys: &CoverKeys) {
    let kept = tracks
        .enumerate()
        .map(|(at, track)| Kept::new(track, keys, at == 0));
    save(path, &kept.collect::<Vec<_>>());
}

/// Write `kept` to `path`, for its owner alone to read: beside the file and
/// renamed over it, so a crash mid-write leaves the old one whole.
pub(super) fn save<T: serde::Serialize>(path: &Path, kept: &T) {
    let text = match serde_json::to_string(kept) {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!("could not encode what {} keeps: {e}", path.display());
            return;
        }
    };
    let staging = path.with_extension("json.tmp");
    let written = crate::config::write_owner_only(&staging, &text)
        .and_then(|()| std::fs::rename(&staging, path));
    if let Err(e) = written {
        tracing::warn!("could not save {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A cover on a server of the listener's own, whose address signs in to
    /// it.
    const SIGNED: &str = "https://nd.test/rest/getCoverArt?u=me&t=token&s=salt";

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("sonora-tui-history-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("history.json")
    }

    #[test]
    fn what_is_saved_comes_back_in_the_same_order() {
        let path = scratch("round-trip");
        let played = [
            Track::sample("Now", "Band", Duration::from_secs(200)),
            Track::sample("Earlier", "Band", Duration::from_secs(100)),
        ];
        save_history(&path, played.iter(), &Default::default());
        let back = load_history(&path, &Default::default());
        let titles: Vec<&str> = back.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Now", "Earlier"]);
        assert_eq!(
            back[0].duration,
            Duration::from_secs(200),
            "the fields survive"
        );
        assert!(
            !path.with_extension("json.tmp").exists(),
            "the staging file is gone"
        );
    }

    /// A history can play a station again in a later run, when nothing is
    /// left of the Session it came from.
    #[test]
    fn a_station_another_listener_shared_is_still_theirs_in_the_next_run() {
        let path = scratch("shared-station");
        let station = |address: &str| Track {
            id: crate::domain::TrackId(format!("station:{address}")),
            ..Track::sample("Radio", "", Duration::ZERO)
        };
        music::stations::note_shared("http://this-run.example/theirs");
        let played = [
            station("http://this-run.example/theirs"),
            station("http://this-run.example/own"),
            Track::sample("Song", "Band", Duration::from_secs(200)),
        ];
        save_history(&path, played.iter(), &Default::default());
        assert_eq!(
            load_history(&path, &Default::default()),
            played,
            "the tracks come back whole"
        );
        // The next run starts with nothing noted.
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, text.replace("this-run", "next-run")).unwrap();
        assert!(!music::stations::is_shared(
            "http://next-run.example/theirs"
        ));
        let back = load_history(&path, &Default::default());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!(back[0], station("http://next-run.example/theirs"));
        assert!(music::stations::is_shared("http://next-run.example/theirs"));
        assert!(!music::stations::is_shared("http://next-run.example/own"));
    }

    /// The history draws a cover again in a later run, and it is asked for
    /// then as carefully as when the Session named it.
    #[test]
    fn a_cover_another_listener_picked_is_still_theirs_in_the_next_run() {
        let path = scratch("picked-cover");
        let with_cover = |url: &str| Track {
            cover: Some(url.into()),
            ..Track::sample("Song", "Band", Duration::from_secs(200))
        };
        crate::listening::pick("https://covers.this-run.example/theirs.jpg");
        let station = Track {
            id: crate::domain::TrackId("station:http://this-run.example/logo-own".into()),
            ..with_cover("https://covers.this-run.example/theirs.jpg")
        };
        let played = [
            with_cover("https://covers.this-run.example/theirs.jpg"),
            with_cover("https://covers.this-run.example/own.jpg"),
            with_cover("https://other.this-run.example/own.jpg"),
            station,
        ];
        save_history(&path, played.iter(), &Default::default());
        assert_eq!(
            load_history(&path, &Default::default()),
            played,
            "the tracks come back whole"
        );
        // The next run starts with nothing noted.
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, text.replace("this-run", "next-run")).unwrap();
        // Only the one picked is marked, whatever else its host serves.
        assert_eq!(text.matches("\"picked\":true").count(), 2, "{text}");
        let theirs = "https://covers.next-run.example/theirs.jpg";
        assert!(!music::picture::is_distrusted(theirs));
        load_history(&path, &Default::default());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert!(music::picture::is_distrusted(theirs));
        assert!(crate::listening::picked(theirs));
        assert!(!crate::listening::picked(
            "https://covers.next-run.example/own.jpg"
        ));
        assert!(!music::picture::is_distrusted(
            "https://other.next-run.example/own.jpg"
        ));
        // A station of the listener's own under such a cover stays their own.
        assert!(!music::stations::is_shared(
            "http://next-run.example/logo-own"
        ));
    }

    #[test]
    fn a_history_that_cannot_be_written_leaves_the_last_one() {
        let path = scratch("unwritten");
        let kept = Track::sample("Kept", "Band", Duration::from_secs(200));
        save_history(&path, std::iter::once(&kept), &Default::default());
        // A folder in the place of the staging file.
        std::fs::create_dir_all(path.with_extension("json.tmp")).unwrap();
        save_history(&path, std::iter::empty(), &Default::default());
        let left = load_history(&path, &Default::default());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!(left, [kept]);
    }

    #[cfg(unix)]
    #[test]
    fn the_history_is_written_readable_by_its_owner_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let path = scratch("private");
        // One an earlier version wrote, and a staging file a crash left, both
        // readable by every account.
        for left in [path.clone(), path.with_extension("json.tmp")] {
            std::fs::write(&left, "[]").unwrap();
            std::fs::set_permissions(&left, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        let song = Track::sample("Now", "Band", Duration::from_secs(200));
        save_history(&path, std::iter::once(&song), &Default::default());
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{mode:o}");
    }

    /// A song with its `cover` on a server that signs the listener in.
    fn covered(title: &str, cover: &str) -> Track {
        let mut song = Track::sample(title, "Band", Duration::from_secs(200));
        song.cover = Some(cover.into());
        song
    }

    #[test]
    fn the_history_file_says_nothing_of_what_signs_in_to_a_server_and_its_covers_still_show() {
        let plex = "https://plex.test/photo/:/transcode?url=%2Fa&X-Plex-Token=plextoken";
        let path = scratch("bare");
        let songs = [covered("Now", SIGNED), covered("Earlier", plex)];
        let keys = CoverKeys::default();
        save_history(&path, songs.iter(), &keys);
        let saved = std::fs::read_to_string(&path).unwrap();
        for secret in ["u=me", "t=token", "s=salt", "plextoken"] {
            assert!(!saved.contains(secret), "{secret} in {saved}");
        }
        assert!(
            saved.contains("https://nd.test/rest/getCoverArt?"),
            "{saved}"
        );
        assert_eq!(load_history(&path, &keys), songs, "as they were");

        // One an earlier version wrote is written again without.
        let row = |song: &Track| serde_json::to_value(song).unwrap();
        let rows: Vec<_> = songs.iter().map(row).collect();
        std::fs::write(&path, serde_json::json!(rows).to_string()).unwrap();
        assert_eq!(load_history(&path, &CoverKeys::default()), songs);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
    }

    #[test]
    fn a_file_left_with_the_sign_in_of_a_server_signed_out_of_teaches_nothing() {
        let path = scratch("signed-out");
        let songs = [covered("Now", SIGNED)];
        std::fs::write(&path, serde_json::json!(songs).to_string()).unwrap();
        let keys = CoverKeys::default().signed_in([("plex", true), ("subsonic", false)]);
        let back = load_history(&path, &keys);
        assert_eq!(back[0].cover, None);
        assert!(keys.lacks("subsonic", &back[0]) && !keys.lacks("plex", &back[0]));
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("t=token"), "{saved}");
        // Nor once it is signed in to again, before a song read from it does.
        keys.open("subsonic");
        let [mut song] = <[Track; 1]>::try_from(back).unwrap();
        keys.sign(&mut song);
        assert_eq!(song.cover, None);
        keys.learn(&covered("Read", SIGNED));
        keys.sign(&mut song);
        assert_eq!(song.cover.as_deref(), Some(SIGNED));
    }

    #[test]
    fn a_cover_whose_sign_in_is_not_known_is_not_asked_for_and_comes_back_once_it_is() {
        let path = scratch("aside");
        let keys = CoverKeys::default();
        let song = covered("Earlier", SIGNED);
        save_history(&path, std::iter::once(&song), &keys);
        // Signed out of, and no list saved since brings it back.
        keys.forget("subsonic");
        save_history(&path, std::iter::once(&song), &keys);
        let [back] = &mut load_history(&path, &keys)[..] else {
            panic!("one song");
        };
        assert_eq!(back.cover, None, "nothing to draw");
        // Nor is its address lost, however often it is saved without.
        save_history(&path, std::iter::once(&*back), &keys);
        assert_eq!(load_history(&path, &keys), std::slice::from_ref(back));
        // Signed in to again, by another sign-in: the newest song tells it.
        keys.open("subsonic");
        let anew = SIGNED
            .replace("t=token", "t=anew")
            .replace("s=salt", "s=pepper");
        let now = covered("Now", &anew);
        save_history(&path, [&now, &*back].into_iter(), &keys);
        keys.sign(back);
        assert_eq!(back.cover.as_deref(), Some(&*anew));
        assert_eq!(back.unsigned_cover, None);
        // The ones still signed the old way do not have the last word.
        save_history(&path, [&now, &song].into_iter(), &keys);
        let covers = load_history(&path, &keys)
            .into_iter()
            .map(|song| song.cover);
        assert!(covers.eq([Some(anew.clone()), Some(anew.clone())]));
        // The newest song always has it, signed out of in between or not.
        let last = covered("Last", &SIGNED.replace("t=token", "t=last"));
        save_history(&path, [&last, &now].into_iter(), &keys);
        let covers = load_history(&path, &keys)
            .into_iter()
            .map(|song| song.cover);
        assert!(covers.eq([last.cover.clone(), last.cover]));
    }

    #[test]
    fn a_cover_another_listener_picked_is_kept_as_it_came() {
        let path = scratch("picked");
        let theirs = "https://theirs.test/rest/getCoverArt?u=them&t=their&s=own";
        crate::listening::pick(theirs);
        let keys = CoverKeys::default();
        save_history(&path, std::iter::once(&covered("Now", theirs)), &keys);
        assert!(std::fs::read_to_string(&path).unwrap().contains("u=them"));
        let back = load_history(&path, &keys);
        assert_eq!(back[0].cover.as_deref(), Some(theirs));
        // In the next run nothing but the file says who picked it.
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, text.replace("theirs.test", "still-theirs.test")).unwrap();
        let back = load_history(&path, &CoverKeys::default());
        let theirs = theirs.replace("theirs.test", "still-theirs.test");
        assert_eq!(back[0].cover.as_deref(), Some(&*theirs));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("u=them"), "{text}");
    }

    #[test]
    fn a_song_of_the_history_keeps_the_release_its_tags_name_and_one_with_none_saves_none() {
        let path = scratch("release");
        let song = |release: &str, group: &str| {
            let mut song = Track::sample("Now", "Band", Duration::from_secs(200));
            song.musicbrainz.release = release.into();
            song.musicbrainz.group = group.into();
            song
        };
        // Either id alone is a release named.
        let named = [song("r-1", "g-1"), song("r-1", ""), song("", "g-1")];
        save_history(&path, named.iter(), &Default::default());
        assert_eq!(load_history(&path, &Default::default()), named);
        save_history(&path, std::iter::once(&song("", "")), &Default::default());
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("musicbrainz"), "{saved}");
        // A row that names one id alone does not cost the history.
        let row = serde_json::json!([{
            "id": "7", "title": "Now", "artist": "Band", "album": "",
            "duration": {"secs": 200, "nanos": 0}, "cover": null, "tags": [],
            "added": null, "explicit": false, "ai": false, "album_id": null,
            "musicbrainz": {"release": "r-1"},
        }]);
        std::fs::write(&path, row.to_string()).unwrap();
        assert_eq!(
            load_history(&path, &Default::default())[0].musicbrainz,
            song("r-1", "").musicbrainz
        );
    }

    #[test]
    fn a_history_saved_by_an_earlier_version_still_loads() {
        // A track as v0.24 wrote it, with the one artist id it kept. A
        // field this version reads and that file lacks must not cost the
        // user their whole history.
        let path = scratch("earlier");
        std::fs::write(
            &path,
            r#"[{"id":"7","title":"Song","artist":"A, B","album":"Record",
                "duration":{"secs":200,"nanos":0},"cover":null,"tags":[],
                "added":null,"explicit":false,"ai":false,"radio":null,
                "album_id":"77","artist_id":"88"}]"#,
        )
        .unwrap();
        let back = load_history(&path, &Default::default());
        let titles: Vec<&str> = back.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Song"]);
    }

    #[test]
    fn a_history_saved_by_an_earlier_version_keeps_its_covers_home() {
        // It does not say which songs came from a server of the listener's
        // own, whose cover addresses sign in to it.
        let path = scratch("unsaid");
        let row = serde_json::json!([{
            "id": "7", "title": "Song", "artist": "Band", "album": "Record",
            "duration": {"secs": 200, "nanos": 0}, "cover": SIGNED, "tags": [],
            "added": null, "explicit": false, "ai": false, "radio": null,
            "album_id": "77",
        }]);
        std::fs::write(&path, row.to_string()).unwrap();
        let back = load_history(&path, &Default::default());
        assert_eq!(back[0].cover.as_deref(), Some(SIGNED), "drawn here");
        assert!(crate::catalogue::shared_track(&back[0]).cover.is_none());
    }

    #[test]
    fn no_file_and_a_broken_file_both_load_as_nothing() {
        let path = scratch("broken");
        assert!(
            load_history(&path, &Default::default()).is_empty(),
            "nothing saved yet"
        );
        std::fs::write(&path, "not json").unwrap();
        assert!(
            load_history(&path, &Default::default()).is_empty(),
            "a broken file is skipped, not fatal"
        );
    }
}
