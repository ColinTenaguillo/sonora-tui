use super::*;

/// A song of `provider`'s, 200 seconds long.
fn song(id: &str) -> Track {
    Track {
        id: Some(TrackId::Provider(id.into())),
        name: format!("Song {id}"),
        playable: true,
        duration: Duration::from_secs(200),
        ..Track::default()
    }
}

/// Playing `id` at `at` seconds here on Deezer, with `ahead` to come.
fn here(id: &str, at: u64, ahead: &[&str]) -> Here {
    Here {
        provider: "deezer",
        public_art: true,
        track: Some(song(id)),
        upcoming: ahead.iter().map(|id| (song(id), false)).collect(),
        playing: true,
        position: Duration::from_secs(at),
        ..Here::default()
    }
}

/// A reply as the server writes it and the link passes it on.
fn reply(json: serde_json::Value) -> Heard {
    Heard::said(serde_json::from_value(json).expect("a reply"))
}

/// The `seq`th state `by` shared, as the server passes it on.
fn says(by: &str, seq: u64, state: serde_json::Value) -> Heard {
    reply(serde_json::json!({"type": "state", "by": by, "seq": seq, "state": state}))
}

/// The answer to a ping sent `trip` ms ago, from a server whose clock is
/// `behind` ms late on this one.
fn pong(trip: u64, behind: u64) -> Heard {
    let now = link::now();
    reply(serde_json::json!({"type": "pong", "t": now - trip, "now": now - behind}))
}

/// A carried track, as a member on `provider` shares it.
fn carried(id: &str, provider: &str) -> serde_json::Value {
    serde_json::json!({"id": id, "name": format!("Song {id}"), "duration": {"secs": 200, "nanos": 0}, "playable": true, "provider": provider})
}

fn state(track: &str, provider: &str, playing: bool, position: u64) -> serde_json::Value {
    serde_json::json!({
        "track": carried(track, provider),
        "upcoming": [carried("b", provider)],
        "playing": playing,
        "position": position,
        "at": link::now(),
    })
}

/// In a session on Deezer, hosting it or not, with what it plays, and what
/// is sent to the server.
fn joined(
    hosting: bool,
    playing: Option<serde_json::Value>,
    here: &Here,
) -> (Listening, UnboundedReceiver<Request>) {
    let mut listening = Listening::default();
    let sent = join(&mut listening, hosting, playing, here);
    (listening, sent)
}

/// Joins a session on Deezer, as `joined` does.
fn join(
    listening: &mut Listening,
    hosting: bool,
    playing: Option<serde_json::Value>,
    here: &Here,
) -> UnboundedReceiver<Request> {
    let (link, sent) = Link::kept();
    listening.link = Some(link);
    listening.asking = true;
    listening.new_place();
    let members = serde_json::json!([
        {"id": "me", "name": "Me", "host": hosting, "provider": "deezer", "features": ["cross-provider"]},
        {"id": "them", "name": "Them", "host": !hosting, "provider": "spotify", "features": ["cross-provider"]},
    ]);
    let joined = serde_json::json!({
        "type": "joined", "code": "123456", "provider": "deezer", "needs": ["cross-provider"],
        "you": "me", "members": members, "state": playing,
    });
    listening.heard(reply(joined), here);
    sent
}

/// The states sent, as what each said plays.
fn shared(sent: &mut UnboundedReceiver<Request>) -> Vec<String> {
    let mut shared = Vec::new();
    while let Ok(request) = sent.try_recv() {
        if let Request::State { state, .. } = request {
            let track = state
                .track
                .as_ref()
                .map_or("nothing".into(), |c| c.name.clone());
            let ahead = state
                .upcoming
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>();
            shared.push(format!(
                "{track} {} then {}",
                state.playing,
                ahead.join(", ")
            ));
        }
    }
    shared
}

/// The orders, written out.
fn orders(listening: &mut Listening) -> Vec<String> {
    let each = listening.orders().into_iter().map(|order| match order {
        Order::Play {
            track,
            at,
            playing,
            ahead,
            upcoming,
        } => {
            let ahead = ahead.map_or(String::new(), |row| format!(" ({row} ahead)"));
            let next = upcoming
                .iter()
                .map(|(t, _)| t.name.as_str())
                .collect::<Vec<_>>();
            format!(
                "play {} at {}s {playing}{ahead} then {}",
                track.name,
                at.as_secs(),
                next.join(", ")
            )
        }
        Order::Upcoming(upcoming) => {
            let next = upcoming
                .iter()
                .map(|(t, _)| t.name.as_str())
                .collect::<Vec<_>>();
            format!("then {}", next.join(", "))
        }
        Order::Seek(at) => format!("seek {}s", at.as_secs()),
        Order::Find(wanted) => {
            let songs = wanted
                .iter()
                .map(|w| w.song().name.as_str())
                .collect::<Vec<_>>();
            format!("find {}", songs.join(", "))
        }
        Order::Say(said) => format!("say {said}"),
        other => format!("{other:?}").to_lowercase(),
    });
    each.collect()
}

#[test]
fn a_session_joined_plays_here_where_it_is() {
    let idle = Here {
        provider: "deezer",
        ..Here::default()
    };
    let (mut listening, mut sent) = joined(false, Some(state("a", "deezer", true, 30_000)), &idle);
    assert_eq!(
        orders(&mut listening),
        ["play Song a at 30s true then Song b"]
    );
    assert!(listening.room().is_some_and(|room| room.cross_provider()));
    // What it was told to play is not the listener's doing.
    let now = here("a", 30, &["b"]);
    listening.carried_out(&now);
    listening.playback(&now);
    assert!(shared(&mut sent).is_empty());
    assert!(orders(&mut listening).is_empty());

    // A session with nothing playing is told what plays here.
    let (_, mut sent) = joined(true, None, &now);
    assert_eq!(shared(&mut sent), ["Song a true then Song b"]);
}

#[test]
fn a_file_or_a_station_of_a_private_network_a_session_hands_out_is_not_played_here() {
    let now = here("a", 30, &["b"]);
    let ordered = |id: &str| {
        // What the session plays as it is joined.
        let playing = state(id, "deezer", true, 0);
        let (joining, _sent) = joined(false, Some(playing.clone()), &now);
        // What another member plays once in it.
        let (mut member, _sent) = joined(false, Some(state("a", "deezer", true, 30_000)), &now);
        orders(&mut member);
        let theirs = serde_json::json!({"type": "state", "by": "them", "seq": 1, "state": playing});
        member.heard(reply(theirs), &now);
        // What is next where the host moves the session on.
        let mut over = state("a", "deezer", true, 200_000);
        over["upcoming"] = serde_json::json!([carried(id, "deezer")]);
        let paused = Here {
            playing: false,
            ..now.clone()
        };
        let (mut host, _sent) = joined(true, Some(over), &paused);
        orders(&mut host);
        host.tick(&paused);
        [joining, member, host].map(|mut listening| orders(&mut listening))
    };
    let played = ordered("x");
    assert!(
        played
            .iter()
            .all(|orders| *orders == ["play Song x at 0s true then Song b"]),
        "{played:?}"
    );
    // A station anyone can reach plays as a song does.
    let tuned = ordered("station:http://ice1.somafm.com/live");
    let radio = "play Song station:http://ice1.somafm.com/live at 0s true then Song b";
    assert!(tuned.iter().all(|orders| *orders == [radio]), "{tuned:?}");
    // What is its sharer's alone is waited out, as a song missing here is.
    for shut in [
        "local:/etc/x.flac",
        "station:http://192.168.1.1/reboot",
        "station:http://nas.lan:8000/live",
        "station:https://me:s3cret@radio.example.org/live",
    ] {
        let said = format!(
            "say Song {shut} only plays for the member who shared it. Playback pauses here until the Session moves on."
        );
        let [joining, member, host] = ordered(shut);
        assert_eq!(joining, ["pause", said.as_str()], "{shut}");
        assert_eq!(member, ["pause", said.as_str()], "{shut}");
        // Playback was paused already where the host moves the session on.
        assert_eq!(host, [said.as_str()], "{shut}");
    }
}

/// The session's queue is every member's: what this app will not play of it
/// is still there for whoever shared it.
#[test]
fn a_station_of_a_private_network_a_session_names_stays_in_its_queue_and_out_of_the_one_here() {
    let lan = "station:http://nas.lan:8000/live";
    let now = here("a", 30, &["b"]);
    // Joining a session that plays one does not put the song here in its
    // place.
    let (mut listening, mut sent) = joined(false, Some(state(lan, "deezer", true, 0)), &now);
    orders(&mut listening);
    let paused = Here {
        playing: false,
        ..now.clone()
    };
    listening.carried_out(&paused);
    listening.playback(&paused);
    assert!(shared(&mut sent).is_empty());
    // One the session has next is not queued here, and is still next for
    // the others once the listener pauses.
    let mut playing = state("x", "deezer", true, 0);
    playing["upcoming"] = serde_json::json!([carried(lan, "deezer"), carried("b", "deezer")]);
    let (mut listening, mut sent) = joined(false, Some(playing), &now);
    assert_eq!(
        orders(&mut listening),
        ["play Song x at 0s true then Song b"]
    );
    let mut there = here("x", 0, &["b"]);
    listening.carried_out(&there);
    there.playing = false;
    listening.playback(&there);
    assert_eq!(
        shared(&mut sent),
        [format!("Song x false then Song {lan}, Song b")]
    );
}

#[test]
fn a_station_of_this_network_is_kept_from_the_session() {
    let station = |address: &str| Track {
        id: Some(TrackId::Station(address.into())),
        name: format!("Radio {address}"),
        playable: true,
        ..Track::default()
    };
    let tuned = |address: &str| Here {
        track: Some(station(address)),
        upcoming: vec![
            (station("http://nas.lan:8000/next"), false),
            (song("b"), false),
        ],
        ..here("a", 0, &[])
    };
    // A station anyone can reach is shared as a song is.
    let (_, mut sent) = joined(true, None, &tuned("http://ice1.somafm.com/live"));
    assert_eq!(
        shared(&mut sent),
        ["Radio http://ice1.somafm.com/live true then Song b"]
    );
    // One of this network is not, and tuning to another is nothing to tell.
    let (mut listening, mut sent) = joined(true, None, &tuned("http://192.168.1.20:8000/live"));
    assert_eq!(shared(&mut sent), ["nothing true then Song b"]);
    listening.playback(&tuned("http://192.168.1.21:8000/live"));
    assert!(shared(&mut sent).is_empty());
    // Nor is one whose address signs in to it, which would hand the others
    // the listener's name and password.
    for signed in [
        "https://me:s3cret@radio.example.org/live",
        "https://me@radio.example.org/live",
        "https://:s3cret@radio.example.org/live",
    ] {
        let (_, mut sent) = joined(true, None, &tuned(signed));
        assert_eq!(shared(&mut sent), ["nothing true then Song b"], "{signed}");
    }
}

/// What holds a station to public addresses is that another listener picked
/// it: the listener's own plays from wherever its name leads at home.
#[test]
fn a_station_the_session_brings_is_noted_as_another_listener_s_and_the_listener_s_own_is_not() {
    let shared = music::stations::is_shared;
    let station = |address: &str| Track {
        id: Some(TrackId::Station(address.into())),
        name: "Radio".into(),
        playable: true,
        ..Track::default()
    };
    // The listener's own, shared with the session, echoed by the server and
    // then named by a member who pauses it. The address of one was typed
    // with a space after it.
    let own = Here {
        track: Some(station("http://own.example/live")),
        upcoming: vec![
            (station("http://own.example/next"), true),
            (station("http://own.example/typed "), true),
        ],
        ..here("a", 0, &[])
    };
    let (mut listening, _sent) = joined(true, None, &own);
    let mut theirs = serde_json::json!({
        "track": carried("station:http://own.example/live", "deezer"),
        "upcoming": [
            carried("station:http://own.example/next", "deezer"),
            carried("station:http://own.example/typed ", "deezer"),
        ],
        "queued": [0, 1], "playing": true, "position": 0, "at": link::now(),
    });
    listening.heard(says("me", 1, theirs.clone()), &own);
    theirs["playing"] = false.into();
    listening.heard(says("them", 1, theirs.clone()), &own);
    assert_eq!(orders(&mut listening), ["pause"]);
    assert!(!shared("http://own.example/live"));
    assert!(!shared("http://own.example/next"));
    // One a member puts on, and one they queue behind it.
    theirs["track"] = carried("station:http://brought.example/live", "deezer");
    theirs["upcoming"][0] = carried("station:http://brought.example/next", "deezer");
    assert!(!shared("http://brought.example/live"));
    listening.heard(says("them", 2, theirs.clone()), &own);
    assert!(shared("http://brought.example/live"));
    assert!(shared("http://brought.example/next"));
    assert!(!shared("http://own.example/live"));
    // One queued behind what already plays here, after the listener's own.
    let now = Here {
        track: Some(station("http://brought.example/live")),
        ..own.clone()
    };
    theirs["upcoming"] = serde_json::json!([
        carried("station:http://own.example/next", "deezer"),
        carried("station:http://brought.example/later", "deezer"),
    ]);
    listening.heard(says("them", 3, theirs.clone()), &now);
    assert!(shared("http://brought.example/later"));
    assert!(!shared("http://own.example/next"));
    // The listener's own that a member goes back to, once neither waits
    // here any longer.
    let past = Here {
        upcoming: Vec::new(),
        ..now.clone()
    };
    theirs["track"] = carried("station:http://own.example/live", "deezer");
    theirs["upcoming"] = serde_json::json!([carried("station:http://own.example/next", "deezer")]);
    listening.heard(says("them", 4, theirs), &past);
    let went_back = "play Song station:http://own.example/live at 0s false then Song station:http://own.example/next";
    assert_eq!(orders(&mut listening).last(), Some(&went_back.to_owned()));
    assert!(!shared("http://own.example/live"));
    assert!(!shared("http://own.example/next"));
    // Nor one a member names with a space more than its address has, or
    // with the one it has.
    let spaced = serde_json::json!({
        "track": carried("station:http://own.example/next ", "deezer"),
        "upcoming": [carried("station:http://own.example/typed ", "deezer")],
        "playing": true, "position": 0, "at": link::now(),
    });
    listening.heard(says("them", 5, spaced), &past);
    assert_eq!(orders(&mut listening).len(), 1);
    assert!(!shared("http://own.example/next"));
    assert!(!shared("http://own.example/typed"));
    // Nor in the session left and joined again, which still has them.
    listening.leave();
    let mut again = state("x", "deezer", true, 0);
    again["upcoming"] = serde_json::json!([carried("station:http://own.example/live", "deezer")]);
    let _sent = join(&mut listening, false, Some(again), &past);
    let back_in = "play Song x at 0s true then Song station:http://own.example/live";
    assert_eq!(orders(&mut listening).last(), Some(&back_in.to_owned()));
    assert!(!shared("http://own.example/live"));
}

#[test]
fn what_the_listener_does_here_is_shared_and_what_the_others_do_is_followed() {
    let mut now = here("a", 30, &["b"]);
    let (mut listening, mut sent) = joined(false, Some(state("a", "deezer", true, 30_000)), &now);
    orders(&mut listening);
    listening.carried_out(&now);
    now.playing = false;
    listening.playback(&now);
    assert_eq!(shared(&mut sent), ["Song a false then Song b"]);
    now.seeks += 1;
    now.position = Duration::from_secs(90);
    listening.playback(&now);
    assert_eq!(shared(&mut sent), ["Song a false then Song b"]);
    now.upcoming.clear();
    listening.playback(&now);
    assert_eq!(shared(&mut sent), ["Song a false then "]);
    let echo = |seq| {
        reply(
            serde_json::json!({"type": "state", "by": "me", "seq": seq, "state": state("a", "deezer", false, 90_000)}),
        )
    };
    listening.heard(echo(3), &now);

    // Another member resumes further on: played from there, and not sent
    // back.
    let theirs = serde_json::json!({"type": "state", "by": "them", "seq": 1, "state": state("a", "deezer", true, 120_000)});
    listening.heard(reply(theirs), &now);
    assert_eq!(
        orders(&mut listening),
        ["then Song b", "resume", "seek 120s"]
    );
    now.playing = true;
    now.position = Duration::from_secs(120);
    now.upcoming = vec![(song("b"), false)];
    now.seeks += 1;
    listening.carried_out(&now);
    listening.playback(&now);
    assert!(shared(&mut sent).is_empty());

    // A state of theirs sent before ours was echoed is older than it.
    now.playing = false;
    listening.playback(&now);
    let older = serde_json::json!({"type": "state", "by": "them", "seq": 5, "state": state("b", "deezer", true, 0)});
    listening.heard(reply(older), &now);
    assert!(orders(&mut listening).is_empty());
    listening.heard(echo(4), &now);
    let newer = serde_json::json!({"type": "state", "by": "them", "seq": 6, "state": state("b", "deezer", true, 0)});
    listening.heard(reply(newer), &now);
    assert_eq!(
        orders(&mut listening),
        ["play Song b at 0s true (0 ahead) then Song b"]
    );
}

/// A song found here, as a lookup answers.
fn hit(id: &str) -> Found {
    Found::Here(std::sync::Arc::new(logic::matching::Hit {
        track: song(id),
        proof: logic::matching::Proof::Isrc,
        drift: None,
        score: None,
    }))
}

/// The songs asked to be looked for, and the other orders written out.
fn finds(listening: &mut Listening) -> (Vec<Wanted>, Vec<String>) {
    let mut wanted = Vec::new();
    let mut rest = Vec::new();
    for order in listening.orders() {
        match order {
            Order::Find(asked) => wanted.extend(asked),
            other => {
                listening.orders.push(other);
                rest.extend(orders(listening));
            }
        }
    }
    (wanted, rest)
}

#[test]
fn a_song_from_another_service_is_looked_for_here_and_held_for_until_found() {
    let mut now = here("a", 30, &[]);
    let (mut listening, mut sent) = joined(false, Some(state("x", "spotify", true, 10_000)), &now);
    let (wanted, rest) = finds(&mut listening);
    let songs: Vec<&str> = wanted.iter().map(|w| w.song().name.as_str()).collect();
    assert_eq!(songs, ["Song x", "Song b"]);
    assert_eq!(rest, ["pause"]);
    assert_eq!(
        listening.held().as_deref(),
        Some("Looking for Song x on your service")
    );
    assert!(listening.held_from_moving_on());
    now.playing = false;
    listening.playback(&now);
    assert!(shared(&mut sent).is_empty(), "a hold is not the listener's");

    // Found as another song here, and played as such; the one not found is
    // left out here.
    let found = wanted.into_iter().map(|w| {
        let found = match w.song().name.as_str() {
            "Song x" => hit("x-dz"),
            _ => Found::Missing,
        };
        (w, found)
    });
    listening.found(found.collect(), "deezer", &now);
    assert_eq!(orders(&mut listening), ["play Song x-dz at 10s true then "]);
    assert_eq!(listening.held(), None);

    // Played here, it goes back as the song the session shares, with the
    // one missing here kept.
    let mut now = here("x-dz", 10, &[]);
    listening.carried_out(&now);
    now.playing = false;
    listening.playback(&now);
    assert_eq!(shared(&mut sent), ["Song x false then Song b"]);
}

/// The songs of `wanted`, each found here under its id with "-dz" behind it.
fn all_found(wanted: Vec<Wanted>) -> Vec<(Wanted, Found)> {
    let found = |w: Wanted| {
        let hit = hit(&format!("{}-dz", &w.song().name["Song ".len()..]));
        (w, hit)
    };
    wanted.into_iter().map(found).collect()
}

/// In a session that plays x of Spotify, with b to e to come: x to d were
/// found here and play, and e is still looked for.
fn with_e_looked_for() -> (Listening, UnboundedReceiver<Request>, Vec<Wanted>) {
    let idle = Here {
        provider: "deezer",
        ..Here::default()
    };
    let mut playing = state("x", "spotify", true, 10_000);
    let upcoming = ["b", "c", "d", "e"].map(|id| carried(id, "spotify"));
    playing["upcoming"] = upcoming.to_vec().into();
    let (mut listening, sent) = joined(false, Some(playing), &idle);
    let (first, _) = finds(&mut listening);
    listening.found(all_found(first), "deezer", &idle);
    let (e, _) = finds(&mut listening);
    listening.carried_out(&here("x-dz", 10, &["b-dz", "c-dz", "d-dz"]));
    (listening, sent, e)
}

#[test]
fn a_song_found_late_joins_the_queue_here_and_leaves_what_plays_alone() {
    let loading = |id, at, ahead: &[&str]| Here {
        loading: true,
        ..here(id, at, ahead)
    };
    let over = Here {
        ends: 1,
        ..here("b-dz", 1, &["c-dz", "d-dz"])
    };
    for (mut now, queue, told) in [
        // While x loads here, while b does, which this app moved the
        // session to and which it hears as paused until then, and once the
        // copy of x here was over before the host's.
        (
            loading("x-dz", 10, &["b-dz", "c-dz", "d-dz"]),
            "then Song b-dz, Song c-dz, Song d-dz, Song e-dz",
            "Song x false then Song b, Song c, Song d, Song e",
        ),
        (
            loading("b-dz", 0, &["c-dz", "d-dz"]),
            "then Song c-dz, Song d-dz, Song e-dz",
            "Song b false then Song c, Song d, Song e",
        ),
        (
            over,
            "then Song c-dz, Song d-dz, Song e-dz",
            "Song b false then Song c, Song d, Song e",
        ),
    ] {
        let (mut listening, mut sent, e) = with_e_looked_for();
        listening.playback(&now);
        shared(&mut sent);
        listening.found(all_found(e), "deezer", &now);
        assert_eq!(orders(&mut listening), [queue]);
        // A pause here then leaves it in everyone's queue.
        now.upcoming.push((song("e-dz"), false));
        listening.carried_out(&now);
        now.playing = false;
        listening.playback(&now);
        assert_eq!(shared(&mut sent), [told]);
    }
}

#[test]
fn a_song_found_while_the_last_one_plays_out_joins_the_queue_as_the_next_one_starts() {
    let (mut listening, mut sent, e) = with_e_looked_for();
    let now = here("x-dz", 198, &["b-dz", "c-dz", "d-dz"]);
    let mut moved = state("b", "spotify", true, 0);
    let upcoming = ["c", "d", "e"].map(|id| carried(id, "spotify"));
    moved["upcoming"] = upcoming.to_vec().into();
    listening.heard(says("them", 1, moved), &now);
    listening.found(all_found(e), "deezer", &now);
    assert!(orders(&mut listening).is_empty(), "x is left to end");
    listening.playback(&here("b-dz", 0, &["c-dz", "d-dz"]));
    assert_eq!(
        orders(&mut listening),
        ["then Song c-dz, Song d-dz, Song e-dz"]
    );
    let told = shared(&mut sent);
    assert!(told.is_empty(), "nobody changed the queue: {told:?}");
}

#[test]
fn moving_to_another_song_of_the_session_keeps_the_ones_missing_here() {
    // Playing x of a session on Spotify, with b, x again, u, d and u again
    // to come, and no u on the service here.
    let in_step = || {
        let now = here("a", 30, &[]);
        let mut playing = state("x", "spotify", true, 10_000);
        let upcoming = ["b", "x", "u", "d", "u"].map(|id| carried(id, "spotify"));
        playing["upcoming"] = upcoming.to_vec().into();
        let (mut listening, sent) = joined(false, Some(playing), &now);
        let (wanted, _) = finds(&mut listening);
        let found = wanted.into_iter().map(|w| {
            let found = match w.song().name.as_str() {
                "Song u" => Found::Missing,
                name => hit(&format!("{}-dz", &name["Song ".len()..])),
            };
            (w, found)
        });
        listening.found(found.collect(), "deezer", &now);
        listening.orders();
        listening.carried_out(&here("x-dz", 10, &["b-dz", "x-dz", "d-dz"]));
        (listening, sent)
    };
    for (now, told) in [
        // The next song, the one after it, which is x again, and the last.
        (
            here("b-dz", 0, &["x-dz", "d-dz"]),
            "Song b true then Song x, Song u, Song d, Song u",
        ),
        (
            here("x-dz", 0, &["d-dz"]),
            "Song x true then Song u, Song d, Song u",
        ),
        (here("d-dz", 0, &[]), "Song d true then Song u"),
        // One played here before the session's, and the one before that.
        (
            here("a", 0, &["x-dz", "b-dz", "x-dz", "d-dz"]),
            "Song a true then Song x, Song b, Song x, Song u, Song d, Song u",
        ),
        (
            here("z", 0, &["a", "x-dz", "b-dz", "x-dz", "d-dz"]),
            "Song z true then Song a, Song x, Song b, Song x, Song u, Song d, Song u",
        ),
        // Over a queue changed here as well: by another list, after a song
        // more are to follow and after the last, then by one that stops at b.
        (here("b-dz", 0, &["e"]), "Song b true then Song e"),
        (here("d-dz", 0, &["e"]), "Song d true then Song e"),
        (
            here("a", 0, &["x-dz", "b-dz"]),
            "Song a true then Song x, Song b",
        ),
    ] {
        let (mut listening, mut sent) = in_step();
        listening.playback(&now);
        assert_eq!(shared(&mut sent), [told]);
    }
}

#[test]
fn going_back_in_a_queue_longer_than_the_session_is_told_of_keeps_the_ones_missing_here() {
    let list: Vec<String> = (0..WINDOW).map(|n| n.to_string()).collect();
    let list: Vec<&str> = list.iter().map(String::as_str).collect();
    let now = here("x", 10, &list);
    // A friend on another service queued u before the list of this one, and
    // v comes after it. Neither is here.
    let mut playing = state("x", "deezer", true, 10_000);
    let ours = list.iter().map(|id| carried(id, "deezer"));
    let queued = std::iter::once(carried("u", "spotify"));
    let last = std::iter::once(carried("v", "spotify"));
    playing["upcoming"] = queued.chain(ours).chain(last).collect();
    playing["queued"] = serde_json::json!([0]);
    let (mut listening, mut sent) = joined(false, Some(playing), &now);
    let (wanted, _) = finds(&mut listening);
    let missing = wanted.into_iter().map(|w| (w, Found::Missing));
    listening.found(missing.collect(), "deezer", &now);
    listening.carried_out(&now);
    // The song before, with x and one song less of the list to come. It is
    // told of again as it starts.
    let ahead: Vec<&str> = std::iter::once("x").chain(list).take(WINDOW).collect();
    let mut back = here("a", 0, &ahead);
    for loading in [true, false] {
        back.loading = loading;
        listening.playback(&back);
        let told = shared(&mut sent);
        let start = format!("Song a {} then Song x, Song u, Song 0, Song 1,", !loading);
        assert!(told[0].starts_with(&start), "{told:?}");
        let end = format!("Song {}, Song v", WINDOW - 2);
        assert!(told[0].ends_with(&end), "{told:?}");
    }
}

#[test]
fn a_host_going_back_from_a_song_missing_here_keeps_the_others_in_the_queue() {
    // b waits here while the session plays x, which is not here.
    let mut now = here("b", 0, &["d"]);
    now.playing = false;
    let mut playing = state("x", "spotify", true, 10_000);
    let upcoming = [("b", "deezer"), ("u", "spotify"), ("d", "deezer")];
    playing["upcoming"] = upcoming.map(|(id, on)| carried(id, on)).to_vec().into();
    let (mut listening, mut sent) = joined(true, Some(playing), &now);
    let (wanted, _) = finds(&mut listening);
    let missing = wanted.into_iter().map(|w| (w, Found::Missing));
    listening.found(missing.collect(), "deezer", &now);
    listening.orders();
    let mut back = here("a", 0, &["b", "d"]);
    back.starts = 1;
    listening.playback(&back);
    assert_eq!(
        shared(&mut sent),
        ["Song a true then Song b, Song u, Song d"]
    );
}

#[test]
fn a_song_missing_here_holds_playback_and_says_so_once() {
    let now = here("a", 30, &[]);
    let (mut listening, _sent) = joined(false, Some(state("x", "spotify", true, 10_000)), &now);
    let (wanted, _) = finds(&mut listening);
    let missing = wanted.into_iter().map(|w| (w, Found::Missing));
    listening.found(missing.collect(), "deezer", &now);
    let said = orders(&mut listening);
    assert_eq!(
        said,
        [
            "pause",
            "say Song x is not on this service. Playback pauses here until the Session moves on."
        ]
    );
    assert_eq!(
        listening.held().as_deref(),
        Some("Waiting until the Session moves on from Song x")
    );
    listening.tick(&now);
    assert_eq!(orders(&mut listening), ["pause"], "said once");
    // A lookup that answers for another service says nothing of this one.
    listening.found(Vec::new(), "spotify", &now);
    assert!(orders(&mut listening).is_empty());
}

#[test]
fn the_host_moves_the_session_on_when_its_song_ends_here_and_a_member_does_not() {
    let mut now = here("a", 199, &["b"]);
    for hosting in [true, false] {
        let (mut listening, mut sent) =
            joined(hosting, Some(state("a", "deezer", true, 199_000)), &now);
        orders(&mut listening);
        listening.carried_out(&now);
        let mut ended = here("b", 0, &[]);
        ended.ends = now.ends + 1;
        listening.playback(&ended);
        let told = shared(&mut sent);
        match hosting {
            true => assert_eq!(told, ["Song b true then "]),
            false => assert!(told.is_empty(), "{told:?}"),
        }
    }
    // A host whose copy here is over before the session's moves it on too.
    now = here("x-dz", 0, &[]);
    now.playing = false;
    let (mut listening, mut sent) = joined(true, Some(state("a", "deezer", true, 200_000)), &now);
    listening.orders();
    listening.tick(&now);
    assert_eq!(shared(&mut sent), ["Song b true then "]);
}

#[test]
fn playback_here_out_of_step_is_moved_back_on_the_next_check() {
    let mut now = here("a", 30, &["b"]);
    let (mut listening, _sent) = joined(false, Some(state("a", "deezer", true, 30_000)), &now);
    orders(&mut listening);
    listening.carried_out(&now);
    listening.tick(&now);
    assert!(orders(&mut listening).is_empty(), "in step");
    now.position = Duration::from_secs(25);
    listening.checked = None;
    listening.tick(&now);
    assert_eq!(orders(&mut listening), ["seek 30s"]);
    // Not before the next check is due.
    listening.tick(&now);
    assert!(orders(&mut listening).is_empty());
    // Past the end of the copy here, it waits paused.
    listening.checked = None;
    now.track.as_mut().expect("a track").duration = Duration::from_secs(20);
    listening.tick(&now);
    assert_eq!(orders(&mut listening), ["pause"]);
}

#[test]
fn a_dropped_connection_is_tried_again_later_each_time_then_given_up() {
    let now = here("a", 30, &[]);
    let (mut listening, _sent) = joined(false, None, &now);
    let mut waits = Vec::new();
    for _ in 0..RETRIES {
        listening.heard(Heard::Lost, &now);
        assert!(listening.reconnecting());
        let due = listening.retry.take().expect("tried again");
        waits.push(
            due.saturating_duration_since(Instant::now())
                .as_secs_f64()
                .round() as u64,
        );
    }
    assert_eq!(waits, [1, 2, 4, 8, 16, 16, 16, 16]);
    listening.heard(Heard::Lost, &now);
    assert!(listening.room().is_none());
    assert_eq!(
        orders(&mut listening),
        ["say Lost the connection to the Session"]
    );
    // A start that never reached the server says so.
    listening.asking = true;
    listening.heard(Heard::Lost, &now);
    assert_eq!(
        orders(&mut listening),
        ["say Could not reach Sonora Session. Try again later."]
    );
}

#[tokio::test]
async fn a_connection_dropped_with_no_account_in_is_made_again_on_the_service_left() {
    let now = here("a", 30, &["b"]);
    let (mut listening, _sent) = joined(false, Some(state("a", "deezer", true, 30_000)), &now);
    listening.orders();
    let out = Here::default();
    let tidal = Here {
        provider: "tidal",
        ..Here::default()
    };
    for (here, on) in [(&out, "deezer"), (&tidal, "tidal")] {
        let Some(Request::Join { code, provider, .. }) = listening.rejoin(here) else {
            panic!("a join");
        };
        assert_eq!((&*code, provider.as_deref()), ("123456", Some(on)));
    }
    listening.retry = Some(Instant::now());
    listening.tick(&out);
    let asked = listening.orders();
    assert!(matches!(asked[0], Order::Hear(_)), "{asked:?}");
    assert!(listening.reconnecting(), "until the server lets it back in");
}

#[tokio::test]
async fn a_connection_made_again_takes_the_place_left_and_another_session_gets_its_own() {
    // By the secret the place goes by, and as the member it was: told by
    // the code alone, the others would see it come in once more beside the
    // one that dropped.
    let now = here("a", 30, &["b"]);
    let me = || ("Me".to_owned(), None);
    let server = || "ws://127.0.0.1:9/ws".to_owned();
    let mut listening = Listening::default();
    listening.join("123456", server(), me(), &now);
    let place = listening.place.clone().expect("a place");
    let asked = |listening: &Listening| match listening.rejoin(&now) {
        Some(Request::Join { token, was, .. }) => (token, was),
        other => panic!("{other:?}"),
    };
    let members = serde_json::json!([{"id": "me", "name": "Me", "host": false}]);
    let joined = serde_json::json!({
        "type": "joined", "code": "123456", "provider": "deezer", "needs": [],
        "you": "me", "members": members, "state": null,
    });
    listening.heard(reply(joined), &now);
    assert_eq!(asked(&listening), (place.token.clone(), Some("me".into())));
    listening.heard(Heard::Lost, &now);
    assert_eq!(asked(&listening), (place.token.clone(), Some("me".into())));

    // The place is under another name: the answer to a join that took it
    // back never came. Asked for once more, by its secret alone.
    let moved = || reply(serde_json::json!({"type": "error", "reason": "moved"}));
    listening.asking = true;
    listening.heard(moved(), &now);
    assert!(listening.reconnecting(), "the session goes on");
    assert_eq!(asked(&listening), (place.token.clone(), None));
    listening.orders();
    listening.tick(&now);
    let orders = listening.orders();
    assert!(matches!(orders[..], [Order::Hear(_)]), "{orders:?}");
    let mut over = Listening {
        room: listening.room.clone(),
        asking: true,
        ..Listening::default()
    };
    over.heard(moved(), &now);
    assert!(over.room().is_none(), "and only once");

    listening.leave();
    assert_eq!(listening.place, None, "gone with the session");
    listening.start(server(), me(), &now);
    let next = listening.place.clone().expect("a place");
    assert!(!next.is_for(&place), "nobody there can take the next one");
}

#[test]
fn a_start_or_join_turned_down_says_why_and_anything_else_only_goes_to_the_log() {
    let now = here("a", 30, &[]);
    let refused = |reason: &str, provider: Option<&str>| {
        let mut listening = Listening {
            asking: true,
            ..Listening::default()
        };
        let error = serde_json::json!({"type": "error", "reason": reason, "provider": provider});
        listening.heard(reply(error), &now);
        assert!(listening.room().is_none() && !listening.asking());
        orders(&mut listening)
    };
    assert_eq!(
        refused("not_found", None),
        ["say No Session goes by that code."]
    );
    assert_eq!(refused("full", None), ["say That Session is full."]);
    let other = refused("provider", Some("tidal"));
    assert_eq!(
        other,
        ["say This Session plays from TIDAL. Sign in to TIDAL to join it."]
    );
    let unknown = refused("something_new", None);
    assert_eq!(unknown, ["say The Session could not be started or joined."]);
    let (mut listening, _) = joined(false, None, &now);
    orders(&mut listening);
    let error = serde_json::json!({"type": "error", "reason": "busy"});
    listening.heard(reply(error), &now);
    assert!(listening.room().is_some());
    assert!(orders(&mut listening).is_empty());
}

#[test]
fn only_the_host_removes_a_member_and_leaving_says_whose_session_ended() {
    let now = here("a", 30, &[]);
    for hosting in [true, false] {
        let (mut listening, mut sent) = joined(hosting, None, &now);
        while sent.try_recv().is_ok() {}
        listening.kick("them");
        let kicked = std::iter::from_fn(|| sent.try_recv().ok());
        let kicked = kicked.filter(|r| matches!(r, Request::Kick { member } if member == "them"));
        assert_eq!(kicked.count(), usize::from(hosting));
        listening.orders();
        listening.leave();
        let said = match hosting {
            true => "say Session ended",
            false => "say You left the Session",
        };
        assert_eq!(orders(&mut listening), [said]);
        assert!(matches!(sent.try_recv(), Ok(Request::Leave)));
    }
    let (mut listening, _) = joined(false, None, &now);
    listening.heard(reply(serde_json::json!({"type": "kicked"})), &now);
    assert!(listening.room().is_none());
}

#[test]
fn the_session_sees_what_is_queued_by_hand_and_the_next_twenty_of_the_list() {
    let list = (0..30).map(|i| (song(&i.to_string()), i % 10 == 0));
    let seen = shared_upcoming(list);
    let named: Vec<String> = seen.iter().map(|(t, _)| t.name.clone()).collect();
    // Three by hand, among twenty of the list.
    assert_eq!(named.len(), 23, "{named:?}");
    assert_eq!(named.last().map(String::as_str), Some("Song 22"));
    let many = (0..300).map(|i| (song(&i.to_string()), true));
    assert_eq!(shared_upcoming(many).len(), UPCOMING);
    // A station of this network is no one else's to play: it is left out
    // before the list's twenty are counted.
    let home = Track {
        id: Some(TrackId::Station("http://192.168.1.20:8000/live".into())),
        name: "Home".into(),
        ..Track::default()
    };
    let list = (0..30).map(|i| (song(&i.to_string()), false));
    let seen = shared_upcoming(
        [(home.clone(), false), (home, true)]
            .into_iter()
            .chain(list),
    );
    let named: Vec<String> = seen.iter().map(|(t, _)| t.name.clone()).collect();
    assert_eq!(named.len(), 20, "{named:?}");
    assert_eq!(named.last().map(String::as_str), Some("Song 19"));
}

#[test]
fn a_song_that_will_not_load_here_keeps_the_session_on_it() {
    let mut now = here("a", 30, &["b"]);
    let (mut listening, mut sent) = joined(false, Some(state("a", "deezer", true, 30_000)), &now);
    orders(&mut listening);
    listening.carried_out(&now);
    now.fails += 1;
    now.failed = Some(TrackId::Provider("a".into()));
    listening.playback(&now);
    assert!(shared(&mut sent).is_empty(), "not shared as the listener's");
    let said = orders(&mut listening);
    assert_eq!(
        said,
        [
            "pause",
            "say Song a will not play here. Playback pauses here until the Session moves on."
        ]
    );
    assert_eq!(
        listening.held().as_deref(),
        Some("Waiting until the Session moves on from Song a")
    );
}

#[test]
fn a_member_signed_in_to_another_service_stays_where_each_plays_their_own() {
    let now = here("a", 30, &[]);
    let (mut listening, mut sent) = joined(false, None, &now);
    let mut tidal = now.clone();
    tidal.provider = "tidal";
    listening.signed_in(&tidal);
    let told = std::iter::from_fn(|| sent.try_recv().ok());
    let told = told.filter(|r| matches!(r, Request::Provider { provider } if provider == "tidal"));
    assert_eq!(told.count(), 1);
    assert!(listening.room().is_some());
    // Where everyone plays the session's own service, another one leaves.
    listening.room.as_mut().expect("in it").needs.clear();
    listening.signed_in(&tidal);
    assert!(listening.room().is_none());
}

#[test]
fn the_session_s_songs_are_looked_for_again_on_the_service_signed_in_to_next() {
    let now = here("a", 30, &[]);
    let (mut listening, _sent) = joined(false, Some(state("x", "spotify", true, 10_000)), &now);
    let (wanted, _) = finds(&mut listening);
    listening.found(all_found(wanted), "deezer", &now);
    listening.orders();
    // x would not load on Deezer.
    let mut now = here("x-dz", 10, &["b-dz"]);
    listening.carried_out(&now);
    (now.fails, now.failed) = (1, Some(TrackId::Provider("x-dz".into())));
    listening.playback(&now);
    listening.orders();

    let tidal = Here {
        provider: "tidal",
        ..Here::default()
    };
    listening.signed_in(&tidal);
    let (wanted, rest) = finds(&mut listening);
    let songs: Vec<&str> = wanted.iter().map(|w| w.song().name.as_str()).collect();
    assert_eq!(songs, ["Song x", "Song b"]);
    assert!(rest.is_empty(), "nothing plays by Deezer's ids: {rest:?}");
    // TIDAL has x too, and under the id that would not load on Deezer.
    listening.found(all_found(wanted), "tidal", &tidal);
    let play = "play Song x-dz at 10s true then Song b-dz";
    assert_eq!(orders(&mut listening), [play]);
}

/// Following a friend who plays x of their own `server`, then 1234 and b:
/// the one here has x as 11 and 1234 as 987, and lacks b.
fn beside_another(server: &'static str) -> (Listening, UnboundedReceiver<Request>) {
    let on = |here| Here {
        provider: server,
        ..here
    };
    let now = on(here("a", 30, &[]));
    let mut playing = state("x", server, true, 10_000);
    playing["upcoming"] = vec![carried("1234", server), carried("b", server)].into();
    let (mut listening, sent) = joined(false, Some(playing), &now);
    let (wanted, rest) = finds(&mut listening);
    let songs: Vec<&str> = wanted.iter().map(|w| w.song().name.as_str()).collect();
    assert_eq!(songs, ["Song x", "Song 1234", "Song b"], "{server}");
    assert_eq!(rest, ["pause"]);
    let found = wanted.into_iter().map(|w| {
        let found = match w.song().name.as_str() {
            "Song x" => hit("11"),
            "Song 1234" => hit("987"),
            _ => Found::Missing,
        };
        (w, found)
    });
    listening.found(found.collect(), server, &now);
    let play = "play Song 11 at 10s true then Song 987";
    assert_eq!(orders(&mut listening), [play]);
    listening.carried_out(&on(here("11", 10, &["987"])));
    (listening, sent)
}

#[test]
fn a_song_of_a_friend_s_own_server_is_looked_for_on_the_one_here() {
    for server in ["plex", "jellyfin", "subsonic"] {
        beside_another(server);
    }
}

#[test]
fn a_song_of_the_server_here_is_not_the_one_a_friend_s_has_under_its_id() {
    // Under another title, and under the same one with another length.
    for (name, secs) in [("Own", 200), ("Song 1234", 90)] {
        let (mut listening, mut sent) = beside_another("plex");
        let own = Here {
            provider: "plex",
            track: Some(Track {
                name: name.into(),
                duration: Duration::from_secs(secs),
                ..song("1234")
            }),
            ..here("1234", 0, &[])
        };
        listening.playback(&own);
        // Played alone, without what the friend had behind theirs.
        let told = shared(&mut sent);
        assert_eq!(told, [format!("{name} true then ")], "{secs}s");
        // The friend pauses it, and it is still the one here.
        let mut paused = state("1234", "plex", false, 0);
        paused["track"]["name"] = name.into();
        paused["track"]["duration"]["secs"] = secs.into();
        paused["upcoming"] = serde_json::json!([]);
        listening.heard(says("me", 1, paused.clone()), &own);
        listening.heard(says("them", 1, paused), &own);
        assert_eq!(orders(&mut listening), ["pause"], "{name}, {secs}s");
    }
}

#[test]
fn signing_in_again_to_one_s_own_server_leaves_its_song_playing() {
    let now = Here {
        provider: "plex",
        ..here("1234", 10, &["c"])
    };
    let (mut listening, _sent) = joined(true, None, &now);
    listening.signed_in(&now);
    let asked = orders(&mut listening);
    assert!(asked.is_empty(), "{asked:?}");
}

#[test]
fn a_session_waits_while_no_account_is_in_and_goes_on_with_the_next_service() {
    let now = here("a", 30, &["b"]);
    let (mut listening, mut sent) = joined(false, Some(state("a", "deezer", true, 30_000)), &now);
    listening.orders();
    listening.carried_out(&now);
    // Leaving a service empties the player.
    listening.playback(&Here::default());
    assert!(shared(&mut sent).is_empty(), "nobody stopped the music");
    let tidal = Here {
        provider: "tidal",
        public_art: true,
        ..Here::default()
    };
    listening.signed_in(&tidal);
    let (wanted, _) = finds(&mut listening);
    let songs: Vec<&str> = wanted.iter().map(|w| w.song().name.as_str()).collect();
    assert_eq!(songs, ["Song a", "Song b"]);
}

#[test]
fn a_host_with_no_account_in_still_moves_the_session_on_through_its_own_queue() {
    // A sign-in that expired leaves what plays playing to its end.
    let now = here("a", 199, &["b", "c"]);
    let (mut listening, mut sent) = joined(true, Some(state("a", "deezer", true, 199_000)), &now);
    listening.orders();
    listening.carried_out(&now);
    let mut ended = here("b", 0, &["c"]);
    ended.provider = "";
    ended.ends = 1;
    listening.playback(&ended);
    assert_eq!(shared(&mut sent), ["Song b true then "]);
    assert!(orders(&mut listening).is_empty());
    // Leaving a service empties the player, and the song is over all the same.
    let (mut listening, mut sent) = joined(true, Some(state("a", "deezer", true, 200_000)), &now);
    listening.tick(&Here::default());
    assert_eq!(shared(&mut sent), ["Song b true then "]);
}

#[test]
fn a_song_heard_of_with_no_account_in_is_looked_for_once_one_is() {
    let now = here("a", 30, &["b"]);
    let (mut listening, _sent) = joined(false, Some(state("a", "deezer", true, 30_000)), &now);
    listening.orders();
    listening.carried_out(&now);
    // A sign-in that expired leaves what plays playing.
    let mut out = now.clone();
    out.provider = "";
    listening.heard(says("them", 1, state("c", "deezer", true, 0)), &out);
    assert!(orders(&mut listening).is_empty());
    // The answer to a lookup nobody could make asks for no other.
    listening.found(Vec::new(), "", &out);
    assert!(orders(&mut listening).is_empty());
    listening.signed_in(&now);
    let told = orders(&mut listening);
    assert!(
        matches!(told.as_slice(), [play] if play.starts_with("play Song c")),
        "{told:?}"
    );
}

#[test]
fn the_session_s_next_song_waits_for_the_one_here_to_play_out() {
    let mut now = here("a", 198, &["b"]);
    let (mut listening, mut sent) = joined(false, Some(state("a", "deezer", true, 198_000)), &now);
    orders(&mut listening);
    listening.carried_out(&now);
    let next = serde_json::json!({"type": "state", "by": "them", "seq": 1, "state": state("b", "deezer", true, 0)});
    listening.heard(reply(next), &now);
    assert!(orders(&mut listening).is_empty(), "left to end");
    listening.deferred = Some(Instant::now() - LATE);
    now.position = Duration::from_secs(199);
    listening.playback(&now);
    assert_eq!(
        orders(&mut listening),
        ["play Song b at 0s true (0 ahead) then Song b"]
    );
    let told = shared(&mut sent);
    assert!(told.is_empty(), "the others stay on b: {told:?}");
}

#[test]
fn the_session_s_next_song_already_waiting_does_not_start_once_the_timer_stopped_playback() {
    for hosting in [false, true] {
        let now = here("a", 198, &["b"]);
        let (mut listening, mut sent) =
            joined(hosting, Some(state("a", "deezer", true, 198_000)), &now);
        listening.orders();
        listening.carried_out(&now);
        let mut moved = state("b", "deezer", true, 0);
        moved["upcoming"] = serde_json::json!([carried("c", "deezer")]);
        listening.heard(says("them", 1, moved), &now);
        assert!(orders(&mut listening).is_empty(), "left to end");
        listening.doze();
        let mut held = here("b", 0, &["c"]);
        held.playing = false;
        listening.playback(&held);
        assert!(orders(&mut listening).is_empty(), "hosting {hosting}");
        assert_eq!(shared(&mut sent), ["Song b false then Song c"]);
        // Played later, b is left to end in its turn: the wait for a to end
        // is over, however long ago it began.
        listening.deferred = listening.deferred.map(|_| Instant::now() - LATE);
        let now = here("b", 198, &["c"]);
        listening.playback(&now);
        listening.heard(says("me", 2, state("b", "deezer", true, 198_000)), &now);
        listening.heard(says("them", 2, state("c", "deezer", true, 0)), &now);
        assert!(orders(&mut listening).is_empty(), "left to end too");
    }
}

/// A member whose sleep timer stopped the music at the end of a, with
/// `upcoming` behind it in the session, and b waiting here.
fn slept(upcoming: &[serde_json::Value]) -> (Listening, UnboundedReceiver<Request>, Here) {
    let now = here("a", 199, &["b"]);
    let mut playing = state("a", "deezer", true, 199_000);
    playing["upcoming"] = upcoming.to_vec().into();
    let (mut listening, mut sent) = joined(false, Some(playing), &now);
    listening.orders();
    listening.carried_out(&now);
    listening.doze();
    let mut held = here("b", 0, &[]);
    held.playing = false;
    listening.playback(&held);
    assert_eq!(shared(&mut sent), ["Song b false then "]);
    listening.heard(says("me", 1, state("b", "deezer", false, 0)), &held);
    (listening, sent, held)
}

#[test]
fn the_host_s_own_move_to_the_next_song_is_no_press_on_play_once_the_timer_stopped_it() {
    // Even where that song is yet to be looked for here, or where the
    // session knew of none, and the host starts its list again.
    let (b, c) = (carried("b", "deezer"), carried("c", "spotify"));
    for (upcoming, next) in [
        (vec![b.clone()], b.clone()),
        (vec![c.clone(), b], c),
        (vec![], carried("z", "deezer")),
    ] {
        let (mut listening, mut sent, held) = slept(&upcoming);
        let mut moved = state("b", "deezer", true, 0);
        moved["track"] = next;
        listening.heard(says("them", 1, moved), &held);
        assert!(shared(&mut sent)[0].starts_with("Song b false then "));
        let told = orders(&mut listening);
        assert!(!told.iter().any(|o| o == "resume" || o.starts_with("play")));
        // The host answered, play is play again.
        listening.heard(says("me", 2, state("b", "deezer", false, 0)), &held);
        listening.heard(says("them", 2, state("b", "deezer", true, 0)), &held);
        assert!(orders(&mut listening).contains(&"resume".to_owned()));
    }
}

#[test]
fn music_the_timer_stopped_for_the_session_plays_again_for_whoever_starts_some() {
    let next = [carried("b", "deezer")];
    // Play, once the host's own move would have come.
    let (mut listening, _sent, held) = slept(&next);
    listening.dozed = listening.dozed.map(|(at, next)| (at - CROSSED, next));
    listening.heard(says("them", 1, state("b", "deezer", true, 0)), &held);
    assert!(orders(&mut listening).contains(&"resume".to_owned()));
    // Another song, at once.
    let (mut listening, _sent, held) = slept(&next);
    listening.heard(says("them", 1, state("z", "deezer", true, 0)), &held);
    let told = orders(&mut listening);
    assert!(told[0].starts_with("play Song z"), "{told:?}");
    // Play, at once, from anyone but the host.
    let (mut listening, _sent, held) = slept(&next);
    listening.heard(says("kim", 1, state("b", "deezer", true, 0)), &held);
    assert!(orders(&mut listening).contains(&"resume".to_owned()));
    // And a session joined right after plays, as none was moved on before.
    let mut alone = Listening::default();
    alone.doze();
    assert!(alone.dozed.is_none());
}

#[test]
fn every_refusal_says_why_in_the_listener_s_words() {
    let said = |reason: &str, provider: Option<&str>, rejoining| {
        let reason = serde_json::from_value(serde_json::json!(reason)).expect("a reason");
        refusal(reason, provider, rejoining)
    };
    assert_eq!(said("not_found", None, true), "Session ended");
    assert_eq!(
        said("rate_limited", None, false),
        "Too many wrong codes. Try again in a few minutes."
    );
    assert!(said("too_many", None, false).starts_with("Your network already hosts"));
    assert_eq!(
        said("provider", None, false),
        "This Session plays from another service. Sign in to another service to join it."
    );
    assert!(said("unsupported", None, false).contains("different services"));
    for other in ["busy", "version", "invalid"] {
        assert_eq!(
            said(other, None, false),
            "The Session could not be started or joined."
        );
    }
}

#[test]
fn a_clean_copy_found_for_an_explicit_song_is_said_once() {
    let now = here("a", 30, &[]);
    let mut explicit = state("x", "spotify", true, 10_000);
    explicit["track"]["explicit"] = true.into();
    let (mut listening, _sent) = joined(false, Some(explicit.clone()), &now);
    let (wanted, _) = finds(&mut listening);
    let found = wanted.into_iter().map(|w| {
        let found = match w.song().name.as_str() {
            "Song x" => hit("x-clean"),
            _ => Found::Missing,
        };
        (w, found)
    });
    listening.found(found.collect(), "deezer", &now);
    let said =
        "say Only a clean copy of Song x is on this service, so that is the one playing here.";
    assert!(orders(&mut listening).contains(&said.to_owned()));
    // Heard again, it is not said again.
    let again = serde_json::json!({"type": "state", "by": "them", "seq": 1, "state": explicit});
    listening.heard(reply(again), &now);
    assert!(!orders(&mut listening).iter().any(|o| o.starts_with("say")));
}

#[test]
fn a_lookup_s_outcome_prints_as_the_song_found_or_what_came_of_it() {
    assert_eq!(format!("{:?}", hit("x-dz")), "Song x-dz");
    assert_eq!(format!("{:?}", Found::Missing), "missing");
    assert_eq!(format!("{:?}", Found::Failed), "failed");
}

#[test]
fn the_members_follow_the_server_and_the_host_ending_it_ends_it_here() {
    let now = here("a", 30, &[]);
    let (mut listening, _sent) = joined(false, None, &now);
    orders(&mut listening);
    let members = serde_json::json!({"type": "members", "needs": [], "members": [
        {"id": "me", "name": "Me", "host": false},
        {"id": "them", "name": "Them", "host": true},
        {"id": "new", "name": "New", "host": false},
    ]});
    listening.heard(reply(members), &now);
    let room = listening.room().expect("in it");
    assert_eq!(room.members.len(), 3);
    assert!(!room.cross_provider(), "the session asks for less now");
    listening.heard(reply(serde_json::json!({"type": "ended"})), &now);
    assert!(listening.room().is_none());
    assert_eq!(orders(&mut listening), ["say Session ended"]);
}

#[test]
fn another_member_s_state_on_the_same_song_seeks_here_only_past_what_is_heard() {
    // Playing, it seeks past a drift of a quarter of a second, not below.
    for (at, seeks) in [(31_000, true), (30_100, false)] {
        let mut now = here("a", 30, &[]);
        now.position = Duration::from_millis(at);
        let (mut listening, _sent) = joined(false, Some(state("a", "deezer", true, 30_000)), &now);
        orders(&mut listening);
        listening.carried_out(&now);
        let theirs = serde_json::json!({"type": "state", "by": "them", "seq": 1, "state": state("a", "deezer", true, 30_000)});
        listening.heard(reply(theirs), &now);
        let told = orders(&mut listening);
        assert_eq!(
            told.contains(&"seek 30s".to_owned()),
            seeks,
            "{at}: {told:?}"
        );
    }
    // Paused, a fifth of a second is already too far.
    let mut now = here("a", 30, &[]);
    now.playing = false;
    now.position = Duration::from_millis(30_200);
    let (mut listening, _sent) = joined(false, Some(state("a", "deezer", false, 30_000)), &now);
    assert!(orders(&mut listening).contains(&"seek 30s".to_owned()));
}

#[test]
fn a_song_plays_from_where_it_is_whatever_the_server_s_clock_says() {
    let now = here("a", 30, &["b"]);
    let (mut listening, _sent) = joined(false, Some(state("a", "deezer", true, 30_000)), &now);
    orders(&mut listening);
    // A minute behind. An answer that took four seconds may be wrong by two
    // of them: the one believed is the one that came at once, though it is
    // neither the first nor the last.
    for trip in [4_000, 0, 4_000] {
        listening.heard(pong(trip, 60_000), &now);
    }
    let mut theirs = state("z", "deezer", true, 30_000);
    theirs["at"] = (link::now() - 60_000).into();
    listening.heard(says("them", 1, theirs), &now);
    assert_eq!(
        orders(&mut listening),
        ["play Song z at 30s true then Song b"]
    );
}

#[test]
fn what_plays_here_is_shared_from_where_it_will_be_once_the_server_has_it() {
    let mut now = here("a", 30, &["b"]);
    let (mut listening, mut sent) = joined(false, Some(state("a", "deezer", true, 30_000)), &now);
    orders(&mut listening);
    for trip in [8_000, 4_000, 8_000] {
        listening.heard(pong(trip, 0), &now);
    }
    // Two seconds away by the quickest answer: a paused song has not moved
    // by then.
    for (playing, at) in [(true, 32), (false, 30)] {
        now.playing = playing;
        now.seeks += 1;
        listening.playback(&now);
        let Ok(Request::State { state, .. }) = sent.try_recv() else {
            panic!("a state");
        };
        assert_eq!(state.position / 1_000, at, "playing: {playing}");
    }
}

#[test]
fn what_the_shell_made_of_an_order_is_not_shared_back_as_the_listener_s() {
    let now = here("x", 0, &[]);
    let (mut listening, mut sent) = joined(false, Some(state("a", "deezer", true, 0)), &now);
    orders(&mut listening);
    // The shell played a, with the rest of its list behind what was shared.
    let played = here("a", 0, &["b", "c"]);
    listening.carried_out(&played);
    listening.playback(&played);
    assert!(shared(&mut sent).is_empty());
}

#[test]
fn a_cover_only_this_app_can_fetch_is_not_shared() {
    let mut now = here("a", 0, &[]);
    now.public_art = false;
    now.track.as_mut().expect("a track").cover = Some("https://private.test/a.jpg".into());
    let (_listening, mut sent) = joined(false, None, &now);
    let covers: Vec<_> = std::iter::from_fn(|| sent.try_recv().ok())
        .filter_map(|request| match request {
            Request::State { state, .. } => state.track.map(|carried| carried.track.cover),
            _ => None,
        })
        .collect();
    assert_eq!(covers, [None]);
}

#[test]
fn a_cover_no_other_app_would_take_is_not_shared() {
    // What the session is told the cover of what plays here is.
    let told = |cover: &str, id: &str| {
        let mut now = here("a", 0, &[]);
        let playing = now.track.as_mut().expect("a track");
        playing.id = serde_json::from_value(id.into()).expect("an id");
        playing.cover = Some(cover.into());
        let (_listening, mut sent) = joined(false, None, &now);
        let state = std::iter::from_fn(|| sent.try_recv().ok()).find_map(|request| match request {
            Request::State { state, .. } => Some(state),
            _ => None,
        });
        let track = state.expect("a state").track.expect("a track");
        track.cover.as_deref().map(str::to_owned)
    };
    // A file here, and a host of this network, which is another one there.
    let long = format!("https://covers.example/{}", "a".repeat(2048));
    for kept in [
        "file:///home/me/Music/a.jpg",
        "http://192.168.1.1/a.jpg",
        "https://localhost/a.jpg",
        "http://covers.example/a.jpg",
        long.as_str(),
    ] {
        assert_eq!(told(kept, "a"), None, "{kept}");
    }
    let public = "https://covers.example/a.jpg";
    assert_eq!(told(public, "a").as_deref(), Some(public));
    // A station's logo is its own, whatever the service of the account
    // does with its covers: one whose address holds a key stays here.
    let station = "station:http://ice1.somafm.com/live";
    assert_eq!(told(public, station).as_deref(), Some(public));
    let keyed = "https://covers.example/logo.png?token=1";
    assert_eq!(told(keyed, station), None);
    assert_eq!(told(keyed, "a").as_deref(), Some(keyed), "a song's");
}

#[test]
fn a_song_is_never_played_from_further_in_than_any_song_runs() {
    // A state the server took at the start of time, of a song that names
    // no length to hold the count to. Paused, it has not moved since.
    let cases = [
        (true, music::LONGEST_TRACK),
        (false, Duration::from_secs(7)),
    ];
    for (playing, reached) in cases {
        let mut taken = state("a", "deezer", playing, 7_000);
        taken["at"] = 0.into();
        taken["track"]["duration"] = serde_json::json!({"secs": 0, "nanos": 0});
        let (mut listening, _sent) = joined(false, Some(taken), &here("x", 0, &[]));
        let from: Vec<_> = (listening.orders().into_iter())
            .filter_map(|order| match order {
                Order::Play { at, .. } => Some(at),
                _ => None,
            })
            .collect();
        assert_eq!(from, [reached], "playing: {playing}");
    }
}

#[test]
fn the_log_names_a_session_by_the_end_of_its_code_alone() {
    use crate::config::log::tests::{at_debug, Sink};
    let file = Sink::default();
    // Every level a listener can ask the log for.
    tracing::subscriber::with_default(at_debug(file.clone()), || {
        let (mut listening, _sent) = joined(false, None, &here("a", 0, &[]));
        listening.leave();
    });
    // Joining and leaving are both said, of a Session nobody who reads the
    // log can join. A line's time can hold any six digits.
    let written = file.text();
    let said = |line| str::split_once(line, "sonora_tui").map(|(_, said)| said);
    let said: Vec<&str> = written.lines().filter_map(said).collect();
    let named = said.iter().filter(|said| said.contains("listening 56: "));
    assert_eq!(named.count(), 2, "{written}");
    assert!(
        !said.iter().any(|said| said.contains("123456")),
        "{written}"
    );
}

#[test]
fn a_song_to_come_that_names_nothing_is_not_queued_here() {
    let mut playing = state("a", "deezer", true, 0);
    let nameless = serde_json::json!({"name": "x", "provider": "deezer"});
    playing["upcoming"] = serde_json::json!([nameless, carried("b", "deezer")]);
    playing["queued"] = serde_json::json!([1]);
    let (mut listening, _sent) = joined(false, Some(playing), &here("x", 0, &[]));
    let queued: Vec<_> = (listening.orders().into_iter())
        .filter_map(|order| match order {
            Order::Play { upcoming, .. } => Some(upcoming),
            _ => None,
        })
        .flatten()
        .map(|(track, by_hand)| (track.name, by_hand))
        .collect();
    assert_eq!(queued, [("Song b".to_owned(), true)]);
}

#[test]
fn a_clock_reading_no_clock_gives_is_counted_without_a_fault() {
    let now = here("a", 0, &[]);
    let (mut listening, _sent) = joined(false, None, &now);
    listening.heard(pong(10, 0), &now);
    for (t, server) in [(0, i64::MAX as u64), (link::now(), u64::MAX)] {
        let absurd = serde_json::json!({"type": "pong", "t": t, "now": server});
        listening.heard(reply(absurd), &now);
    }
    // The last took no time at all, so it is the one trusted: a clock that
    // far ahead reads as ahead, and not as one behind.
    assert!(listening.server_now() > link::now());
}

#[test]
fn a_member_s_cover_is_shown_only_from_a_public_web_address() {
    // What the shell is given to show once a member plays a song, with one
    // to come, both with `cover`.
    let shown = |cover: &str, now: &Here| -> Vec<Option<String>> {
        let mut playing = state("a", "deezer", true, 0);
        playing["track"]["cover"] = cover.into();
        playing["upcoming"][0]["cover"] = cover.into();
        let (mut listening, _sent) = joined(false, Some(playing), now);
        let mut tracks = Vec::new();
        for order in listening.orders() {
            let upcoming = match order {
                Order::Play {
                    track, upcoming, ..
                } => {
                    tracks.push(*track);
                    upcoming
                }
                Order::Upcoming(upcoming) => upcoming,
                _ => Vec::new(),
            };
            tracks.extend(upcoming.into_iter().map(|(track, _)| track));
        }
        let covers = tracks.into_iter().map(|track| track.cover);
        covers.map(|c| c.as_deref().map(str::to_owned)).collect()
    };
    // Another song plays here, or already the member's.
    let (another, same) = (here("x", 0, &[]), here("a", 0, &[]));
    // A server of the listener's own, which a member has no word in.
    music::picture::trust("https://own.example");
    let long = format!("https://covers.example/{}", "a".repeat(2048));
    for unshown in [
        "file:///dev/zero",
        r"file://\\host\share\a.jpg",
        "http://192.168.1.1/a",
        "http://covers.example/a.jpg",
        "https://192.168.1.1/a.jpg",
        "https://localhost/a.jpg",
        "https://[::1]/a.jpg",
        "https://own.example/rest/getCoverArt?id=1",
        long.as_str(),
    ] {
        assert_eq!(shown(unshown, &another), [None, None], "{unshown}");
        assert_eq!(shown(unshown, &same), [None], "{unshown}, what is to come");
    }
    let public = "https://covers.example/a.jpg";
    let kept = || Some(public.to_owned());
    assert!(!music::picture::is_distrusted(public));
    assert_eq!(shown(public, &another), [kept(), kept()]);
    assert_eq!(shown(public, &same), [kept()]);
    // It is another listener's pick, and asked for as one.
    assert!(music::picture::is_distrusted(public));
    assert!(picked(public));
    // So is each one a member names, of the song playing and of the next.
    let mut both = state("a", "deezer", true, 0);
    both["track"]["cover"] = "https://covers.example/playing.jpg".into();
    both["upcoming"][0]["cover"] = "https://covers.example/next.jpg".into();
    let (mut listening, _sent) = joined(false, Some(both), &another);
    listening.orders();
    assert!(picked("https://covers.example/playing.jpg"));
    assert!(picked("https://covers.example/next.jpg"));
    // A song of another service plays here as this one's own, under the
    // cover this service gives it: nobody's pick.
    let mut theirs = state("x", "spotify", true, 0);
    theirs["track"]["cover"] = "https://theirs.example/x.jpg".into();
    let (mut listening, _sent) = joined(false, Some(theirs), &another);
    let (wanted, _) = finds(&mut listening);
    let ours = "https://ours.example/x.jpg";
    let found = wanted.into_iter().map(|wanted| {
        let hit = logic::matching::Hit {
            track: Track {
                cover: Some(ours.into()),
                ..song("x-dz")
            },
            proof: logic::matching::Proof::Isrc,
            drift: None,
            score: None,
        };
        (wanted, Found::Here(std::sync::Arc::new(hit)))
    });
    listening.found(found.collect(), "deezer", &another);
    let played = listening
        .orders()
        .into_iter()
        .find_map(|order| match order {
            Order::Play { track, .. } => Some(track.cover.as_deref().map(str::to_owned)),
            _ => None,
        });
    assert_eq!(played, Some(Some(ours.to_owned())));
    assert!(!picked(ours));
    assert!(!music::picture::is_distrusted(ours));
    // A service whose own covers are not anyone's to fetch shows no member's.
    let private = Here {
        public_art: false,
        ..another
    };
    assert_eq!(shown(public, &private), [None, None]);
}

#[test]
fn the_host_moving_the_session_on_keeps_what_was_queued_by_hand_marked() {
    let now = here("a", 199, &["b", "c"]);
    let mut playing = state("a", "deezer", true, 199_000);
    playing["upcoming"] = serde_json::json!([carried("b", "deezer"), carried("c", "deezer")]);
    playing["queued"] = serde_json::json!([1]);
    let (mut listening, mut sent) = joined(true, Some(playing), &now);
    orders(&mut listening);
    listening.carried_out(&now);
    let mut ended = here("b", 0, &["c"]);
    ended.ends = now.ends + 1;
    listening.playback(&ended);
    let queued: Vec<_> = std::iter::from_fn(|| sent.try_recv().ok())
        .filter_map(|request| match request {
            Request::State { state, .. } => Some(state.queued),
            _ => None,
        })
        .collect();
    assert_eq!(queued, [vec![0]]);
}

#[test]
fn a_state_of_ours_the_server_turned_down_does_not_hold_back_the_others() {
    let now = here("a", 30, &[]);
    let (mut listening, mut sent) = joined(false, None, &now);
    assert_eq!(shared(&mut sent).len(), 1, "what plays here went out");
    let refused = serde_json::json!({"type": "error", "reason": "invalid"});
    listening.heard(reply(refused), &now);
    orders(&mut listening);
    let theirs = serde_json::json!({"type": "state", "by": "them", "seq": 1, "state": state("b", "deezer", true, 0)});
    listening.heard(reply(theirs), &now);
    let told = orders(&mut listening);
    assert!(
        told.iter().any(|o| o.starts_with("play Song b")),
        "{told:?}"
    );
}

#[test]
fn the_echo_of_an_older_state_of_ours_does_not_pull_playback_back_to_it() {
    let mut now = here("a", 60, &[]);
    let (mut listening, mut sent) = joined(false, Some(state("a", "deezer", true, 60_000)), &now);
    orders(&mut listening);
    listening.carried_out(&now);
    // The listener seeks to 90s, then to 120s: two states out.
    for at in [90, 120] {
        now.position = Duration::from_secs(at);
        now.seeks += 1;
        listening.playback(&now);
    }
    assert_eq!(shared(&mut sent).len(), 2);
    let first = serde_json::json!({"type": "state", "by": "me", "seq": 1, "state": state("a", "deezer", true, 90_000)});
    listening.heard(reply(first), &now);
    listening.checked = None;
    listening.tick(&now);
    assert!(orders(&mut listening).is_empty(), "stays at 120s");
}
