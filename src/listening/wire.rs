//! The messages traded with the Sonora Session server: sonora's own, from
//! its `rooms` crate, so what the protocol gains comes with the pin.

use std::collections::BTreeSet;

use music::{fitted, Isrc, ItemId, Track, LONGEST_TRACK};
use rooms::room::outgoing;

use super::UPCOMING;

pub use rooms::wire::{Capability, Carried, Member, Reason, Reply, Request, Shared, VERSION};

/// The longest id or address kept: as long as sonora lets an address be,
/// and longer than any id a service gives.
const LONGEST: usize = 2048;

/// More than a Session asks of its apps: each one unknown here is a line
/// of the log.
const MOST_NEEDS: usize = 16;

/// The reply held to what this app can draw, save and count with. The
/// server passes on unread what another listener wrote: a name, a queue,
/// a length and a position can be anything, and so can what it says
/// itself, where it is one the listener named.
///
/// What a reply may open is [`super::Listening`]'s to say, which tells
/// the listener's own stations and covers, echoed back in every state,
/// from another member's. sonora's `Reply::vetted` takes each one of a
/// reply for another member's and drops what a member should not have
/// named, which the listener is told of here: it is not what the link
/// calls.
pub fn held(mut reply: Reply) -> Reply {
    // Each kind by name: a kind a later pin brings does not build unheld.
    let (needs, members, state) = match &mut reply {
        Reply::Joined {
            code,
            provider,
            needs,
            members,
            state,
            ..
        } => {
            fitted::name(code);
            fitted::name(provider);
            (Some(needs), Some(members), state.as_mut())
        }
        Reply::Members { members, needs } => (Some(needs), Some(members), None),
        Reply::State { state, .. } => (None, None, Some(state)),
        Reply::Error { provider, .. } => {
            provider.iter_mut().for_each(fitted::name);
            (None, None, None)
        }
        Reply::Pong { .. } | Reply::Ended | Reply::Kicked => (None, None, None),
    };
    if let Some(needs) = needs {
        needs.truncate(MOST_NEEDS);
        needs.iter_mut().for_each(fitted::name);
    }
    for member in members.into_iter().flatten() {
        fitted::name(&mut member.name);
        member.provider.iter_mut().for_each(fitted::name);
        // No face is drawn in a terminal: none is kept to be fetched.
        member.image = None;
    }
    let Some(state) = state else {
        return reply;
    };
    let reach = u64::try_from(LONGEST_TRACK.as_millis()).unwrap_or(u64::MAX);
    state.position = state.position.min(reach);
    state.upcoming.truncate(UPCOMING);
    let kept = state.upcoming.len();
    let marks = state.queued.drain(..).filter(|at| *at < kept);
    let marks: BTreeSet<usize> = marks.collect();
    state.queued = marks.into_iter().collect();
    for carried in state.track.iter_mut().chain(&mut state.upcoming) {
        carried.provider.iter_mut().for_each(fitted::name);
        carried.track = taken(&carried.track);
    }
    // No app shares a song that names nothing: none plays, as where a
    // member plays what cannot be shared.
    state.track.take_if(|carried| carried.id.is_none());
    reply
}

/// A song as this app takes it from a member: what an app tells of one,
/// so a field no app sends is not read from one that does, each at a size
/// it can be. An id or a cover's address longer than any is names
/// nothing and is taken off, of the song, its album or one of its artists.
/// The code of the recording is read here, once, and is the twelve
/// characters of one or none.
fn taken(track: &Track) -> Track {
    let endless = |id: &ItemId| id.as_str().len() > LONGEST;
    let mut taken = outgoing(track, false).fitted();
    // Whether it may be fetched is the Session's to say, as what a reply
    // may open is.
    taken.cover = track.cover.clone().filter(|cover| cover.len() <= LONGEST);
    taken.duration = music::length(taken.duration);
    taken.id.take_if(|id| id.to_string().len() > LONGEST);
    taken.album_id.take_if(|id| endless(id));
    let credited = taken.artist_refs.iter().cloned().map(|mut artist| {
        artist.id.take_if(|id| endless(id));
        artist
    });
    taken.artist_refs = credited.collect();
    taken.meta.edit(|meta| {
        let code = meta.isrc.take().and_then(|code| Isrc::read(&code));
        meta.isrc = code.map(|code| code.to_string());
    });
    taken
}

/// `shared` once its `n`th upcoming track plays, counted from 0, with
/// what follows that one still to come.
pub fn moved_to(shared: &Shared, n: usize) -> Option<Shared> {
    let track = shared.upcoming.get(n)?.clone();
    let queued = shared.queued.iter();
    Some(Shared {
        track: Some(track),
        upcoming: shared.upcoming[n + 1..].to_vec(),
        queued: queued.filter_map(|at| at.checked_sub(n + 1)).collect(),
        ..*shared
    })
}

#[cfg(test)]
mod tests {
    use music::Track;

    use super::*;

    #[test]
    fn a_name_is_held_in_every_reply_that_brings_one() {
        let long = "n".repeat(5_000);
        let read = |reply: serde_json::Value| {
            let reply: Reply = serde_json::from_value(reply).expect("a reply");
            held(reply)
        };
        let members = serde_json::json!({
            "type": "members", "needs": vec![long.as_str(); 40],
            "members": [{"id": "them", "name": long, "host": false, "provider": long}],
        });
        let Reply::Members { members, needs } = read(members) else {
            panic!("the members");
        };
        let slug = members[0].provider.as_ref().expect("their service");
        assert!(members[0].name.len() < long.len() && slug.len() < long.len());
        assert!(needs[0].len() < long.len(), "what the Session asks");
        assert_eq!(needs.len(), MOST_NEEDS, "each is a line of the log");

        let state = serde_json::json!({
            "type": "state", "by": "them", "seq": 1,
            "state": {"track": {"id": "a", "name": long}, "playing": true, "position": 0},
        });
        let Reply::State { state, .. } = read(state) else {
            panic!("a state");
        };
        assert!(state.track.expect("a song").name.len() < long.len());

        let refused = serde_json::json!({"type": "error", "reason": "provider", "provider": long});
        let Reply::Error { provider, .. } = read(refused) else {
            panic!("a refusal");
        };
        assert!(provider.expect("a service").len() < long.len());

        // A mark that names no song of the queue is none.
        let song = |id: &str| serde_json::json!({"id": id, "name": id, "isrc": "gb-aap-03-00011"});
        let mut marked = serde_json::json!({
            "type": "state", "by": "them", "seq": 2,
            "state": {
                "track": song("a"), "upcoming": [song("b"), song("c"), song("d")],
                "queued": [50, 2, 3], "playing": true, "position": 0,
            },
        });
        let padded = format!("GBAAP0300011{}", "-".repeat(5_000));
        marked["state"]["upcoming"][0]["isrc"] = padded.into();
        let Reply::State { state, .. } = read(marked) else {
            panic!("a state");
        };
        assert_eq!(state.queued, [2]);
        // A code of a recording is read once, however its app wrote it.
        let codes = state.track.iter().chain(&state.upcoming[..1]);
        let codes: Vec<_> = codes.map(|song| song.meta.isrc.as_deref()).collect();
        assert_eq!(codes, [Some("GBAAP0300011"); 2]);

        // What says nothing another listener wrote is passed on as it is.
        let pong = read(serde_json::json!({"type": "pong", "t": 1, "now": 2}));
        assert!(matches!(pong, Reply::Pong { t: 1, now: 2 }));
    }

    #[test]
    fn a_song_that_names_nothing_is_none_the_session_plays() {
        // No id, or one longer than any is.
        let endless = "i".repeat(3_000);
        for id in [None, Some(endless.as_str())] {
            let said = serde_json::json!({
                "type": "state", "by": "them", "seq": 1,
                "state": {"track": {"id": id, "name": "x"}, "playing": true, "position": 0},
            });
            let said: Reply = serde_json::from_value(said).expect("a reply");
            let Reply::State { state, .. } = held(said) else {
                panic!("a state");
            };
            assert!(state.track.is_none(), "{id:?}");
        }
    }

    #[test]
    fn a_state_moved_on_past_several_tracks_keeps_the_marks_of_those_left() {
        let song = |name: &str| {
            let name = name.into();
            Carried::new(
                Track {
                    name,
                    ..Track::default()
                },
                "deezer",
            )
        };
        let shared = Shared {
            track: Some(song("a")),
            upcoming: ["b", "c", "d", "e"].map(song).to_vec(),
            queued: vec![0, 1, 3],
            playing: false,
            position: 7,
            at: 9,
        };
        let moved = moved_to(&shared, 1).unwrap();
        assert_eq!(moved.track.unwrap().name, "c");
        let left: Vec<_> = moved.upcoming.iter().map(|c| c.name.as_str()).collect();
        assert_eq!((left, moved.queued), (vec!["d", "e"], vec![1]));
        assert!(moved_to(&shared, 4).is_none());
    }
}
