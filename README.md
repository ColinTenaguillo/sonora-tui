<div align="center">

<img src=".github/readme-icon.svg" alt="" width="60" height="60">

<h1>sonora-tui</h1>

<p align="center">
  <a href="CHANGELOG.md">Changelog</a>
  ·
  <a href="#install">Install</a>
  ·
  <a href="#services">Services</a>
  ·
  <a href="#keys">Keys</a>
  ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

[![Build](https://img.shields.io/github/actions/workflow/status/ColinTenaguillo/sonora-tui/ci.yml?style=flat-square&label=build)](https://github.com/ColinTenaguillo/sonora-tui/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ColinTenaguillo/sonora-tui?style=flat-square&label=release)](https://github.com/ColinTenaguillo/sonora-tui/releases/latest)
[![License](https://img.shields.io/github/license/ColinTenaguillo/sonora-tui?style=flat-square&label=license)](LICENSE)
[![Built With Ratatui](https://ratatui.rs/built-with-ratatui/badge.svg)](https://ratatui.rs/)

### A terminal music player for your streaming services

TIDAL, Spotify, Apple Music, Deezer, SoundCloud, YouTube Music, Subsonic, Jellyfin, Plex and your own files —
in the terminal, over [sonora](https://github.com/sonorahq/sonora)'s `music` crate.

</div>

<p align="center">
  <img src="docs/demo.gif" alt="A tour: the home page, a search, a hi-res album playing, the artist page and biography, a track queued next, synced lyrics, the queue, an Explore genre, a fuzzy-filtered and sorted list, zen, themes switched live in Settings, and the key list">
</p>

> **Not part of Sonora.** sonora-tui is an independent project, not affiliated
> with or endorsed by [Sonora](https://github.com/sonorahq/sonora); it builds
> on Sonora's open-source `music` crate. Please report sonora-tui problems
> [here](https://github.com/ColinTenaguillo/sonora-tui/issues), not to the
> Sonora project.

> **Not a piracy tool.** A streaming service needs the same subscription
> here as in its own app: a paid TIDAL account, Spotify Premium, an Apple
> Music subscription. sonora-tui does not export streams, keys or licences,
> and never will.

> **Unofficial.** No streaming service endorses sonora-tui. Several of the
> APIs it uses are private, and can change at any time and break it until
> it is updated.

## Features

- **TIDAL, Spotify, Apple Music, Deezer, SoundCloud, YouTube Music, Subsonic/Navidrome, Jellyfin, Plex**
  and local files — one service at a time, switched from Settings
- The home page, Explore, search, album and artist pages, your playlists
  (in their folders on Spotify, Apple Music and TIDAL), albums, artists
  and favourites, each in its own view. The page of the album, artist or
  playlist the cursor rests on is read ahead, so Enter opens it at once,
  and a search shows each kind it finds as it lands, what your library
  holds among it, then the best match of all above the rest
- An album's page as Sonora's: what kind of release it is, who it is by,
  the day it came out, how many songs it has and how long they run, its
  copyright or label, then its songs, its other versions, an explicit one
  marked `E`, and the albums and artists like it
- An artist's page lists an album or an EP once, as its plainest version, as
  Sonora does: a deluxe edition or a remaster is among the other versions on
  that album's page. Every single is listed, a remix too. **See all** over
  their top tracks lists every song of theirs once, the newest record first,
  with your favourites by them among them, as Sonora's page of an artist's
  songs does; it is offered where they have more songs than the page lists.
  The artists like them come under the records, where the service lists any: TIDAL,
  Spotify, Apple Music, Deezer, Subsonic, Jellyfin and Plex do
- A long album, artist or playlist keeps the screen for its songs: scrolled
  past the first ones, its header is down to three rows, a small cover, the
  name and the filter box, and is back whole near the top, the songs staying
  in place on screen as it changes
- Playback up to **24-bit hi-res** where the service delivers it, gapless,
  normalised from the service's own loudness measure, an equaliser with
  presets, a sleep timer
- A queue with shuffle, smart shuffle (recommended songs mixed into a
  playlist or your saved songs), repeat and autoplay, and favouriting from anywhere
- Zen, to work or study by: the song playing alone on screen, with nothing
  to browse. Pausing, favouriting, adding it to a playlist and the sleep
  timer work from there
- How many times each track was played, in a column of the track lists:
  your own plays on Plex, Subsonic or Jellyfin, and everyone's on
  SoundCloud and where Spotify gives them
- Internet radio stations kept on a Subsonic server, played whatever the
  service
- Apple Music's own stations, on its genre pages and home rows: Enter
  lists what the station plays, as `R` does for a radio, and Apple Music
  files those plays under the station
- New releases: what the artists you follow on Spotify, Apple Music or
  YouTube Music brought out lately, newest first
- Editors' picks: the page of what Spotify's or Apple Music's editors
  picked as new
- Smart playlists, which a Navidrome or Plex server fills from rules on
  the tracks' fields, made and changed from the keyboard
- Synced lyrics, following the track, with how a line in another writing
  system is read under it
- What listeners wrote about the song playing, on YouTube Music and
  SoundCloud
- Scrobbling to Last.fm, Libre.fm, ListenBrainz, Maloja and teal.fm, your
  favourites shared with the first three if you want, and
  play counts and now playing kept on your Plex, Subsonic or Jellyfin server
- Discord Rich Presence
- Sonora Sessions: listening together, in step, with people on Sonora or
  here, each on their own service
- The keyboard's media keys and the desktop's player widget — MPRIS on
  Linux, Now Playing on macOS (none yet on Windows)
- Cover art through the terminal's image protocol, or half blocks where
  there is none, asked only of public addresses and of a server you
  signed in to
- Seven themes, and any colour by hand

## Install

Runs on macOS 12 or later (Apple Silicon, Intel), Linux (x86_64,
aarch64) and Windows (x86_64). On Linux it plays through PipeWire or
PulseAudio, and through ALSA where neither runs.

### Installer script (recommended)

macOS, Linux and Windows, with no administrator rights: the binary goes
into `~/.cargo/bin`, which the script adds to your `PATH` if it is not
there yet.

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/ColinTenaguillo/sonora-tui/releases/latest/download/sonora-tui-installer.sh | sh
```

On Windows, in PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/ColinTenaguillo/sonora-tui/releases/latest/download/sonora-tui-installer.ps1 | iex"
```

#### Updating

At start, a copy installed this way asks GitHub for the latest release.
When a newer one is out, a popup offers to update: `y` quits, installs it
and starts the new version, `n` leaves it until the next start. On
Windows, which cannot replace a program while it runs, the status line
names the command instead.

That command, `sonora-tui-update`, is installed beside the binary: run it
whenever you like to move to the latest release. Running the installer
again does the same. `sonora-tui --version` (or `-V`) prints the version you
have, as does the last line of Settings.

### Homebrew

macOS or Linux. `brew upgrade` brings the next version; the app does not
check for one itself.

```sh
brew install ColinTenaguillo/tap/sonora-tui
```

### Nix

The flake builds on Linux (x86_64, aarch64):

```sh
nix run github:ColinTenaguillo/sonora-tui
```

### Arch Linux

Not on the AUR. The repository carries the PKGBUILD of a binary package,
`sonora-tui-bin` (x86_64, aarch64), which `makepkg` builds from the
release's archive and installs:

```sh
curl -LO https://raw.githubusercontent.com/ColinTenaguillo/sonora-tui/main/packaging/aur/PKGBUILD
makepkg -si
```

The same two commands bring a newer version once the PKGBUILD names it;
the app does not check for one itself.

### Prebuilt archive

Each [release](https://github.com/ColinTenaguillo/sonora-tui/releases/latest)
carries an archive per platform and its SHA-256. Unpack it and put
`sonora-tui` (`sonora-tui.exe` on Windows) on your `PATH`. A newer version
is downloaded the same way, by hand.

### From source

Rust (stable), a C++ compiler for the Widevine host, CMake for the Opus
decoder, and on Linux the ALSA headers:

```sh
sudo apt install build-essential cmake pkg-config libasound2-dev   # Debian, Ubuntu
sudo dnf install gcc-c++ cmake pkg-config alsa-lib-devel            # Fedora
sudo pacman -S base-devel cmake pkgconf alsa-lib                    # Arch
```

```sh
cargo install --git https://github.com/ColinTenaguillo/sonora-tui
```

or from a checkout, `cargo build --release` and run `target/release/sonora-tui`.

## Services

The service comes from the config, and TIDAL is the default:

```toml
[provider]
kind = "tidal"   # spotify, apple, deezer, soundcloud, youtube, subsonic, jellyfin, plex, local
```

Settings (`7`; `8` on a Subsonic server, which lists Radio, and on
YouTube Music signed in, which lists New releases; `9` on Spotify and
Apple Music, which list Editors' picks as well) has the same choice as
its first row: pick a service with `h`/`l`, press Enter, and the app
leaves the one it is on and signs in to the other. On the sign-in screen
itself, `Tab` steps to the next service; in the box that takes cookies,
only while nothing is pasted there. Each service keeps its own session, so
coming back asks nothing.

Each signs in from the same screen, its own way:

| `kind` | How it signs in |
|---|---|
| `tidal` | A code and a link, confirmed in your browser. HiFi Plus for hi-res. See [TIDAL](#tidal) below. |
| `spotify` | A link opens in the browser; authorise there and come back. Needs Premium, and an account Spotify still hands playback keys to: it refuses them to some newer accounts (late 2025 on) whatever their plan. |
| `apple` | Paste the `Cookie` header of a signed-in music.apple.com tab. Playback needs Google's Widevine module: see below. |
| `deezer` | Paste the `Cookie` header (or just the `arl` cookie) of a signed-in deezer.com tab; on a family plan, pick your profile. |
| `soundcloud` | Paste the `Cookie` header of a signed-in soundcloud.com tab. Label releases play on Linux only, with Google's Widevine module: see below. When SoundCloud doubts the app, it asks you to show it you are not a robot in a window of its own: pass the check there and what it stopped goes through; close it and that is given up. |
| `youtube` | `g` to continue as a guest, or paste the `Cookie` header of a signed-in music.youtube.com tab; with several accounts on it, pick one, and switch to another later on the YouTube channel row of Settings. A guest signs in to an account with Enter on the Service row of Settings, or on the sign-in screen. |
| `subsonic` | Server and user asked on the login screen the first time, then kept in the config; from the password, `Shift-Tab` goes back to the user, then to the server, to correct them. The password is typed at sign-in, and the session is kept until the user or the server's address changes, `http://` to `https://` included. At an address changed in Settings or in the config, an empty password signs in with the one kept. The songs played from the old address then show no cover in the history until they are played again from the library. |
| `jellyfin` | The same as `subsonic`; an account with no password signs in with an empty one, and an empty user signs in by Quick Connect. |
| `plex` | A page on plex.tv opens in the browser: approve the sign-in there. With several servers or music libraries on the account, pick one. With a proxy set, the page is shown rather than opened: see [Proxy](#proxy). |
| `local` | Nothing: the first run asks for a folder, and the folders in the config are read at each start. |

In practice the service's own sign-in page opens in a window instead: sign
in there and it closes itself, handing the cookies over. It keeps its own
throwaway session, so your browser's session is not shared and does not
rotate the cookies away. On Linux the window needs WebKitGTK
(`libwebkit2gtk-4.1`, or 4.0), loaded at runtime, and on Windows the
WebView2 runtime, which Windows 11 comes with; on macOS "Continue with
Google" and the like work in it too. Close the window to paste the header
instead, out of the browser's devtools (Network, any request, Request
Headers, the `Cookie` line); Enter on the empty box opens the window
again. Where the window cannot open, that box comes up at once and says why.
Cookies, passwords and tokens are kept
by the provider's own credential store, never written to the config.

What each view shows is what the service answers with. The mixes are
TIDAL's; the local library has no radio. The quality badge shows on any service that names how its stream
is encoded, and on any stream decoded here, local files included. The audio quality in Settings is asked of every service that
has levels to choose from, from the track playing, which is fetched again
where it was; a server or the local files, which have none, play on. Normalisation and gapless are heard as it plays, on any
service but Spotify through Soloist, which starts its player again.

Soloist is Spotify's own player. Set up in Sonora, it plays Spotify here
too: your other Spotify apps then show this queue, and skipping, picking,
reordering or starting a song there does the same here. A newer Soloist is
installed at start, as Sonora does.

On Spotify, Apple Music and YouTube Music (signed in, not as a guest), a
nav entry New releases sits just above Settings: what the artists you
follow brought out in the last six months, newest first, each card with
the day it came out and, unless it is an album, whether it is a single,
an EP or a compilation. A record announced for a later day waits for it:
the list is read again the first time you go to it each day, and by `u`.
Enter opens the album, and `j` past the last row reaches six months
further back while some artist has older ones, asking the service again
only about those, and about any it could not answer for, which the
status line names with the others' releases still listed.

On Spotify and Apple Music, a nav entry Editors' picks sits under Explore:
the page of what the service's editors picked as new, led on Apple Music by
a Featured row whose cards say how the editors file each pick ("New
album"), then their shelves. `u` reads it again, and one that could not be
read says why and is asked for again on the way back to it.

The home page opens as Sonora's does. Quick picks comes first: the ten
things the account played last, as the service lists them, then the
service's picks that are not among them. Where the service picks nothing
(TIDAL, Spotify, Apple Music and Deezer never do, another may have none
for an account), the picks are mixed from the library a moment after the
page: songs and albums saved, or the songs of the playlists and albums
played last where no song is saved, and songs like them from the service's
radio, less those made by AI when Settings skips them. Under it, Recently played is what
was played on this service, the newest first: here, then on the account's
other devices as the service lists them, each album once and the
song itself where it names no album; `o` on it opens the history, where
every play is. Then, wherever New releases is
listed, a row of its newest twenty; then Stations, up to twenty: the
stations the page's rows show, each once, where the service has stations of
its own to play, as Apple Music does, and after them the playlists a server
fills from rules, as Navidrome's smart playlists are; and on Spotify and
Apple Music a row
of Editors' picks, the featured picks or else the first shelf; `o` on
New releases or Editors' picks goes to its entry. A row of the service's
own for one of these
gives way to the app's, unless it opens a page of its own or is Apple
Music's Recently played, which knows what was played on every device; for
Stations, it is a row of nothing but stations that are all on the app's. A
row that arrives while the page is on screen goes below the others, and
takes its place at the top once the page is left, so nothing moves under
the cursor; Stations on screen keeps its cards, and takes the new ones
after them.

On Spotify, Apple Music and TIDAL, Playlists lists the folders the
account files its playlists into before the playlists outside them, each
saying what it holds directly ("3 playlists · 1 folder"), and leaves the
playlists filed in a folder to it; the filter still finds one by name,
keeping its folder. Enter opens a folder: the folders in it, then its
playlists, under the names of the folders around it ("Moods / Calm").
`z` there reads every playlist inside, however deep, and plays all their
tracks shuffled, leaving out one the service fails to read; a list you
start while they are read, or a track you play from the queue, wins over
it. `m` renames the folder under the
cursor, or the one open when it is empty, and `D` deletes it after a `y`,
once what it holds is moved to the folder around it: none of its
playlists goes. `N` makes a playlist in the folder open, or after a Tab
a folder, and `f` moves a playlist or a folder to another, out of its own, or into a new
one. A change shows once the service takes it, one at a time,
even while the service's own listing trails it, as Apple Music's does
for a few minutes.

On Spotify and Apple Music, what you pin comes first in Playlists,
Albums and Profiles, in the order the service keeps the pins, with ↥
before its name (a thumb tack with a Nerd Font), as a list too. `!` pins
the artist, album or playlist under the cursor, or the one whose view is
open, or takes its pin off. The pins are read again once the service
says it made the change, and by `u`; one it took without listing it yet
shows first here until the next reading. The status line says when the
service turned the pin away, as Apple Music does past six pins or for
what is not in the library.

`@` opens the page of an account: the owner of the playlist under the
cursor or of the one open, the person under it in a list of followers,
whoever wrote the comment picked in the comments pane, or the one left at
the moment the cursor is on down a song's page, the one under the cursor
there of those named as having liked that song or of its fans, and your
own where nothing names another; a playlist or a comment that does not say whose it is
opens none, unless the playlist is yours. It
says who they are (their picture in a pane tall enough for it, how many
follow them and they follow, their handle and the first lines of what
they wrote) over what they share, in rows named as Sonora names them:
their playlists and, by service, their uploads, their top, recent or
liked songs, albums and artists. A page with nothing on it says so. Where
the service keeps no such pages, as a folder of files, the status line
says that. On Spotify, Deezer, YouTube Music, SoundCloud and TIDAL, `F` on
someone else's page follows them, or stops: the page says `following` or
`not following` beside their name, and an account that is an artist too
is followed as that artist. On Spotify, Deezer, SoundCloud and TIDAL, a
page starts with links to its `Followers` and to those it is `Following`,
each where there are any: a list of people, read on as the cursor nears
its end, where `Enter` opens someone's page, or the artist they are.
`Go to artist` leads from an account to the artist it also is.

### Subsonic

Navidrome, Gonic, Airsonic — anything that speaks the Subsonic API. The
first run asks for the server and the user and writes them here:

```toml
[provider]
kind = "subsonic"

[subsonic]
server   = "https://music.example.org"
username = "you"
```

A server that keeps several libraries apart (Navidrome's, for one) can be
read one library at a time, or a few together: Enter on the Subsonic
library row in Settings lists them. Navidrome 0.58 and later reads several
at once, and Space ticks as many as wanted; any other server reads the one
highlighted. Enter opens the session again on the choice. The row names
every library the account reads, those picked in Sonora included, since
both keep the same sign-in.

Give the address Navidrome itself answers at: what it serves beside the
Subsonic API, its libraries and its playlists with rules among them, is
asked there alone, and not of another host the address redirects to.

The internet radio stations the server keeps are listed under Radio, a nav
entry only a Subsonic server has, between Profiles and Settings. Enter
plays one, `N` adds one from its name, the address of its stream and
its website, `m` changes the one selected, and `D` removes it after a
`y`. `Space` stops a station rather than pausing it, and plays it again
live, where its broadcast is by then.

### Jellyfin

The music libraries of a Jellyfin server, asked for and kept the same way,
under their own section:

```toml
[provider]
kind = "jellyfin"

[jellyfin]
server   = "https://jellyfin.example.org"
username = "you"
```

Leave the user empty on the sign-in screen to sign in by Quick Connect
instead: the server gives a code, its Quick Connect page opens in the
browser, and approving the code there from an account already signed in
opens the session. The server has to have Quick Connect turned on. Once a
user is kept, the sign-in screen asks for its password instead; go back to
the user with `Shift-Tab` and empty it to be offered Quick Connect again, or
empty the Jellyfin user row in Settings and press Enter on the Service row.
A user signed in as an e-mail address is kept under the name the server
gives it.

### Local files

With no folder named, the sign-in screen asks for one and writes it to the
config. The folders are read at each start, from an index kept under the
cache between runs. Every track and album found is the library, and so are
the artists the albums are by; a guest on a song is there once you follow
them:

```toml
[provider]
kind = "local"

[local]
folders = ["~/Music", "/media/flac"]
```

### Apple Music, SoundCloud and Widevine

Apple's streams are encrypted, and only Google's Widevine module decrypts
them. Nothing ships it — Google publishes nothing anyone may redistribute —
so once an Apple Music account is in, the machine is searched for a
browser's copy. With none, the app offers to download the module from
Google's update service, as Chrome and Kodi get theirs, shows Google's terms
out of the archive, and installs it into its own store only on a second yes.
`SONORA_WIDEVINE_CDM=/path/to/module` names one of your own instead.
Declined, Apple Music keeps its catalogue and refuses to play. SoundCloud's
label releases are encrypted the same way, and play on Linux only: on macOS
and Windows SoundCloud turns the app down with or without the module, and
the status line says so. On Linux, once a SoundCloud account is in, the
module is looked for and offered alike, and declined, those tracks do
not play while the rest of SoundCloud does. Enter on the Service row in
Settings offers it again. The module runs in a process of its own, this
binary started again, so its memory is spent only while an encrypted track
is loaded.

### TIDAL

TIDAL grants full playback only to its own applications, so sonora — like
every third-party TIDAL client — sends the `client_id` of one of them, and
TIDAL believes it is talking to that application. That is a
misrepresentation, and it is worth knowing before you run it. It is nothing
private to you: your login happens in your browser, and your session token
stays on your machine, mode `0600` (on Windows, under your profile's own
access rules).

There is no legitimate way to replace them today:

- TIDAL's developer portal issues credentials, but they are refused for the
  device flow — the code-and-a-link login a terminal needs — with `Client is
  not a Limited Input Device client`.
- Those credentials also cap playback at 30-second previews, and only
  through TIDAL's Player SDK, which has no build for a terminal.
- Device-flow credentials are
  [documented as internal to TIDAL](https://github.com/hmelder/TIDAL/wiki/Authentication),
  and public requests for third-party access have gone
  [unanswered](https://github.com/orgs/tidal-music/discussions/321).

The sign-in goes through the device client, which since April 2026 is
served AAC where it asks for CD-quality FLAC. So the session is then renewed
as TIDAL's Android app client, which is served FLAC at every tier. If TIDAL
refuses that, the session stays on the device client and plays what it is
given.

The pair is sonora's and cannot be set from the config: when TIDAL caps it,
the fix comes with a newer sonora.

## Keys

Press `?` in the app for the full list.

| Key | Action |
|---|---|
| `j` / `k`, `↓` / `↑` | Down / up in the list or grid |
| `Ctrl-d` / `Ctrl-u` | Half a screen down / up |
| `h` / `l`, `←` / `→` | Left / right along a row |
| `J` / `K` | Move through the sidebar |
| `1` – `9` | Straight to a nav entry, by the number beside it — `1` is Music, the last is Settings |
| `Enter` | Open a playlist, folder, album or artist, or play a track |
| `Esc`, `[` | Back one view, or out of the filter or the bio; `Esc` first lets go of the tracks picked with `v`; on the sign-in screen, out of the sign-in under way |
| `Shift-Tab` | On the sign-in screen, from the password of a Subsonic or Jellyfin server back to the user, then to the server's address |
| `]` | Forward again, through views and sections |
| `/` | Filter the current view: case and accents ignored, words in any order, letters in order will do ("kdl" finds Kendrick Lamar, below exact hits), Japanese and Chinese names by their romaji and pinyin, typed in the order they are read ("gunjou" and "qun qing" both find 群青), as in Sonora; albums by their year too ("199" for the nineties) |
| `O` / `I` | Sort a track list by the next of the columns it draws — title, artist, album, genre, year (to the day where the service gives it), date added and date liked (newest first, as in Sonora), plays, time, at random, then back to its own order — or reverse the sort. Where a service dates none of a list's songs, as Navidrome its playlists and Apple Music its songs, date added follows the order the songs were added in, said beside TITLE. Genre, date liked and random are said there too, and are for every list but an artist's songs, the results of a search, the queue and the history: genre where the songs of the list are not all filed under the same ones, as your files and Navidrome file them; date liked where a song of the list is a favourite whose day the service tells (Jellyfin and Plex tell none), or that you liked here; random holds still until the list is opened again or `I` deals another. In a playlist several people add to, and in a blend, both on Spotify, each row names who added it where there is room for the day (101 columns, or 74 with the sidebar away), under that day or in a column of its own where no song has one, `/` finds their songs by that name, and a sort, said beside TITLE where there is no such column, groups them. Reversed, it stays reversed as you move on. Each playlist, every album, Tracks, an artist's page and the list of all an artist's songs open in the sort they were left in, as in Sonora, the next start too. Works on top of `/`, and on an album's page `/` shows in the Tracks heading. Albums, Profiles and Playlists are sorted too, as in Sonora: albums by name, artist, year, date added, date liked, number of tracks or at random; profiles by name, date added, date liked or at random; playlists by name, owner, last change or number of tracks, under their folders, which only the name orders. Each opens in the sort it was left in, said in its heading, what is pinned stays first, and what the service tells of none of them is passed over |
| `*` | Keep a playlist's, an album's or an artist's tracks (all of them, under See all) to your favourites, as Sonora's "Favorites only" does, and `*` again to show them all; the column headers say so while it is on. On Tracks, Albums and Profiles too where the library lists everything — a server, a folder of files — rather than your favourites alone. Where everything listed is a favourite already the key turns nothing on and says so, as Sonora leaves the filter out there. What is taken out of the favourites meanwhile leaves the list at once. Works on top of `/` and under the sort. On Playlists it keeps those the server fills from rules (Navidrome, Plex), as Sonora's "Smart playlists" filter does |
| `s` | Search the catalogue |
| `o` | See all of a row (on Apple Music, read whole from the service where the row has more), or of a section of an artist's page; on the home page's own Recently played, the history |
| `b` | Open an artist's biography |
| `a` / `c` | Open the artist of the selected track or album (picked from a list when it credits several), or the album whose cover you are looking at |
| `w` | Open the selected track's own page, as in Sonora: who it is by, its album, release day, length and streams; where the service counts them, how many liked, reposted and commented on it and who of the people you follow liked it; where it draws one (SoundCloud), the song's waveform, filled as it plays, with a mark under each comment pinned to a moment and what it says as playback passes it; the songs of its album around it, all of them up to fourteen, over "Show full album" past that; what its uploader wrote about it, the first six lines until "Show all"; the first three comments on it, where the service keeps some; who is credited on it, each once, under what they did (past seven, the first five until "Show all"); under "Yours", how often you played it here and when last, the day you liked it and which of your playlists hold it; where the service ranks them, the fans who played it the most; the songs its radio plays after it, under "More like this"; then what kind of song it is and, as small print, its label, tempo, language, ISRC and copyright. `j` and `k` walk the song, those named as having liked it who have a page, its waveform, "Show in folder" for a file on disk, the songs of its album, "Show full album", the web addresses and the times its description names, the moments its comments were left at, its credits, your playlists, its fans who have a page and the songs like it, a pane at a time where the next of them is further; enter plays the song, the album from the row it is on or the songs like it from there as its radio, plays the song from the moment `h` and `l` picked on its waveform, shows its file in the file manager, opens an address in the browser, plays the song from a time such as `1:23`, opens a credit's artist page, the full album or a playlist, the page of someone who liked it or of a fan, unfolds the description or the credits, or opens every comment on the song as `W` does, whatever is playing. On a row of the album or of the songs like it the track keys are that song's |
| `R` | Radio from the selected track, album, playlist or artist, or from the track playing. The service's own radio of an album, playlist or artist where it has one, else a mix of the radios of a few of its songs |
| `t`, `Tab` | Next tab in search; on the sign-in screen, `Tab` alone goes to the next service |
| `v` | Playlists and Albums as covers, or as rows like a track list's (an album's year; a playlist's count, and its length once it has been opened); kept for next time. In a track list, the queue and the history: pick the highlighted row, marked `✓` where its number was, or let it go, and step to the next. `e`, `E`, `P`, `x`, `<` and `>` then act on every picked row on screen instead of the highlighted one, as Enter does in the history. A track stays picked through a filter, a sort or a queue playing on, until `Esc` |
| `Ctrl-a` | Pick every row of the track list, the queue or the history on screen |
| `u` | Put back what `x` took out of the queue or a playlist, while the status line still says so; otherwise read the nav entry on screen again: the home page, Explore or Editors' picks for what the service recommends now, New releases for what came out since, a list for what was added, followed or pinned on another device (a folder of music is read at each start, not by `u`) |
| `Space` | Pause / resume |
| `A` | Favourite the track, or take it out again |
| `F` | Favourite the artist, album, playlist or mix under the cursor, or the one whose view is open; again to take it out. A playlist of your own stays in the library until `D` deletes it. On the page of an account you can follow, follow that account, or stop |
| `!` | Spotify, Apple Music: pin the artist, album or playlist under the cursor, or the one whose view is open, to the top of its list; again to unpin it |
| `@` | Open the page of the account that owns the playlist under the cursor, of the person under it in a list of followers, of whoever wrote the comment picked, of someone named on a song's page as having liked it or as its fan, or the one whose view is open; your own where nothing names another |
| `y` | Copy a link to the selected track, album, playlist or artist; a Navidrome server makes a share for it. It is shown in the status bar, and sent to the clipboard through the terminal (OSC 52), which most pass on; in tmux, with `set -g set-clipboard on` |
| `Y` | Copy a link to the selected track, album or artist that opens on any service, through [sono.rs](https://sono.rs), as Sonora's does. On a public service sono.rs is sent its link there; for one in files, on a server of yours or in the history, which may come from another service, its ISRC makes the link at once, or sono.rs is sent its title and artist. The link copied is then asked of sono.rs, so that its page is ready for whoever opens it |
| `P` | Add the selected track, the tracks picked with `v` (each once), or every track of the album or playlist card under the cursor, to one of your playlists or one shared with you (Spotify, Apple Music, Jellyfin say which those are) — a list with covers and sizes, `/` to search it — or to a new one named on the spot. A smart playlist, whose tracks the server chooses, is not offered |
| `N` | New playlist, or, after a Tab where the service keeps folders, a new folder; either goes in the folder open; on Radio, a new station |
| `m` / `D` | Rename, or delete after a `y`, the playlist open or under the cursor — yours only — or the folder; on Radio, change or remove the station |
| `f` | Spotify, Apple Music, TIDAL: move the playlist or folder open or under the cursor to another folder, out of its folder, or into a new one, picked from every folder by its path (`/` searches them) |
| `V` | Make the playlist open or under the cursor private, or public again — yours only, where the service allows it (Deezer does not); a private one says so beside its maker |
| `x` | Remove the highlighted track, or those picked with `v`, from the queue, or from a playlist of yours or one shared with you. The service hears of a track taken out of a playlist once the status line has stopped saying so: until then `u` puts it back where it was |
| `M` | Local files: make a new playlist of an M3U file, or of a folder of music and every folder inside it, from a path that starts in the music folder; files the library does not hold are left out and counted |
| `X` | Local files: write the playlist open or under the cursor to an M3U8 file, by default one of its name in the music folder |
| `C` | Give the playlist open or under the cursor a cover from a JPEG, PNG or WebP file — yours only, on local files and the services that take one; Enter with no path takes the cover off when it is a picture of yours, not the service's own, and not on SoundCloud, which only replaces one |
| `G` | Navidrome, Plex: a new smart playlist, which the server fills from rules — its name typed first, then the rules |
| `g` | Navidrome, Plex: the rules of the playlist open or under the cursor, yours only, in an editor — on Navidrome an ordinary playlist takes rules too, and keeps its tracks until its first condition is changed. `j` `k` move, `←` `→` change a condition's test or a group's all/any, `f` `F` its field, Enter edits the value, `a` adds a condition, `g` a group, `d` removes one, `s` saves and Esc leaves; when the server refuses the rules, the editor stays up and says why. A rule Sonora has no row for is kept as written |
| `d` | Local files: delete the selected track's file from the disk, after a `y` to the question that names it. It cannot be brought back; the track leaves the lists, the queue and every playlist, and the one playing gives way to the next |
| `T` | Local files: edit the tags of the selected track's file in a form: title, artists, numbers, album, year, genre and the rest, the artists apart by a semicolon. Enter writes them, a new year into the album's other files too, and the folder is read again, so every list shows the track as it now reads; when a file cannot be written, the form stays up and says why, and Enter again, once it can be, writes the rest. Esc instead of Enter leaves the file as it was. Space on the form's last line, Keep file date, gives the file back the date it had once written, so it keeps its place among what was added last; the box stays as it was left. What is playing goes on |
| `<` `>` | In a playlist of yours or one shared with you, in its own order: move the highlighted track up / down, or those picked with `v`, together. In the queue: the same, among what is still to come |
| `n` / `p` | Next / previous in the queue |
| `.` / `,` | Ten seconds forward / back in the track |
| `+` / `-` | Volume up / down, a twentieth at a time |
| `0` | Mute, and again to hear it as loud as before. The bar says so meanwhile, and the next start is not muted |
| `e` / `E` | Queue the selected track, the tracks picked with `v`, or a whole album or playlist, next or after the rest, ahead of what autoplay found |
| `Q` | What is playing next — `j`/`k` to move, `x` to remove, enter to play, `O` to put the album or playlist back in its own order, `i` to switch autoplay off or on, where similar songs can follow: not on a service that finds none, under a radio station, or while the queue repeats |
| `H` | What has been played; Enter queues the song next, and `n` goes to it. After what was played here comes what the service in use lists of the account's plays on any device, as in Sonora's history: Apple Music, Deezer and SoundCloud keep such a list, and so do Jellyfin, Plex and the Subsonic servers that date each play. It is read at sign-in and each time the history opens, a page further back from its last row, and never kept in the history file. One played on another service than the one in use stays listed, and `Y` still finds a link to it; the other keys that act on a track say where it was played instead, as its id there may be another song's here |
| `z` | Shuffle what is to come in the queue; again, over a playlist or your saved songs, smart shuffle: a song the service recommends (marked ✦) after every three of the list's; again, off: the list goes on in its order after its last track played, and those it passed over come back with the next shuffle. In a folder, play the tracks of every playlist in it, however deep, shuffled |
| `r` | Repeat: off, all, one |
| `S` | Sleep timer: 15, 30, 45, 60 minutes, end of track, off |
| `L` | The lyrics, synced where they are — `j`/`k` to scroll, `Esc` to close. Over them, as over the comments, the keys for a track (`A`, `P`, `e`, `w`…) act on the song they are of, and those for the list behind do nothing |
| `W` | YouTube Music, SoundCloud: what listeners wrote about the song playing — `j`/`k` to move, `l`/`h` to show and hide the replies, `m` to read a long comment in full and to cut it again, `Enter` to play from the moment a comment was left at, `@` to open the page of whoever wrote it, `Esc` to close |
| `Z` | Zen: the playing track's cover alone over the bar; `Space`, `A`, `P` and `S` act on it there, `L` puts its lyrics beside the cover — `Z` or `Esc` to leave |
| `B` | Put the sidebar away, the pane taking its width; again to bring it back. Kept for the next start |
| `U` | Sonora Sessions: listen together with people on Sonora, or here. Start a Session and read its six-digit code out, or join a friend's with theirs; whatever anyone in it plays, pauses or seeks to plays the same for everyone, each on the service they are signed in to, a song of another service found on yours. A song yours lacks holds playback here until the Session moves on. The box shows who is in it; its host removes someone with `x`, and leaving ends it for everyone when you host it |
| `?` | The key list; `j`/`k` scroll it on a short terminal, `/` searches it |
| `q` | Quit |

`Esc` steps back rather than quitting: only `q` leaves the app.

### The mouse

A click on a nav entry goes to it. On the bar, a click on shuffle, play or
repeat does what its key does, and one along the progress bar plays the song
from there. A click on a row of a list selects it, and one on the row
already selected plays or opens it, as `Enter` does; a click on a card
opens it, and on a row of the home page `‹` and `›` move along it and
See all opens it whole. The wheel scrolls as `↓` and `↑` do. While the app has the
mouse, the terminal selects text with Shift held (Option in iTerm2); on the
sign-in screen the mouse is left to the terminal, so a drag copies the
address to authorise at.

### Rebinding

Any of the command keys can be moved, by action name, in the config:

```toml
[keys]
quit = "$"
play_pause = "p"
queue_previous = "space"
```

The names are `down`, `up`, `left`, `right`, `sidebar_next`,
`sidebar_previous`, `back`, `forward`, `filter`, `sort`, `sort_reverse`,
`favourites_only`, `search`, `see_all`, `biography`, `open_album`,
`open_artist`, `song`, `track_radio`, `sleep`, `lyrics`, `comments`, `zen`,
`sidebar`, `next_tab`, `play_pause`, `favourite`, `share`,
`share_anywhere`, `queue_next`, `queue_previous`, `seek_forward`,
`seek_back`, `volume_up`, `volume_down`, `mute`, `shuffle`, `repeat`, `queue`,
`history`, `queue_track_next`, `queue_track_last`, `autoplay`, `pick`,
`undo`, `favourite_collection`, `pin`, `account`, `add_to_playlist`, `remove`,
`move_up`, `move_down`, `new_playlist`, `rename`, `delete`,
`move_to_folder`, `visibility`, `import_playlist`, `export_playlist`,
`playlist_cover`, `new_smart_playlist`, `playlist_rules`, `delete_file`,
`edit_tags`, `session`, `help` and `quit`. A key is one character, or
`space`, `tab`, `enter` or `esc`. A rebound action leaves its default key:
binding `quit` to `$` frees `q`. Every letter is already some action's, so
two actions trade keys above: `p` pauses and `space` goes back. An unknown
action, an unreadable key or a key bound twice is reported in the status bar
and skipped. A key that was another action's default is reported too when that
action was left where it was: it has no key until it is given one. Text typed
into a box is never remapped, nor are the keys the sign-in screen names.

### The queue

`Q` shows what is playing next. Three things can be in it, and they are kept
apart the way the services' own clients keep them:

- **Queued** — what you asked for by name. Survives starting another album,
  and plays right after the track you start it on, because you asked for the
  track rather than the album it came from.
- The **album, playlist or mix** you started. Replaced when you start
  another one.
- **Autoplay** — similar tracks, filled in as the queue nears its end, and
  refilled as long as you keep listening. Behind everything else, what you
  queue later with `E` included. Seeded from the last track queued. Dropped
  as soon as there is something real to play, so a radio picked twenty
  minutes ago never resurfaces. On by default; `autoplay = false` under
  `[playback]` in the config, or `i` in the queue view, stops the music at
  the end of the queue. Turned off while you listen, with `i` or in
  Settings, it takes the tracks it found out of what is still to come, as
  Sonora does: the music stops after the last track you asked for, or
  after the one playing where autoplay found it. So does repeating the
  whole queue, which has no end to follow then: `i` says so, as it does
  behind a radio station and on a service that finds no similar tracks.

The queue is there again at the next start, as Sonora's is: with its
shuffle and repeat, on the track it was left on, paused where the music
was. `Space` goes on from there. Each account keeps its own, on each service
and server: leave one for another, and its queue is there on the way back,
unless something is queued already or a Sonora Session is on.

`x` in the queue takes a track out, played or still to come, and `u` puts
back what it took, each where it was, while the status line still says so,
as the Undo on Sonora's toast does. A queue changed meanwhile, by autoplay,
another album or shuffle, takes nothing back.

`<` and `>` move the highlighted row a step up or down, or the rows picked
with `v` together, among what is still to come: what plays and what was
played stay where they are. As in Sonora, a track moved in among those you
queued or right after them, or to the top of what is to come when you
queued none, is queued from then on, and one moved out from among them is
the album's again; a track you asked for goes no further down than where
autoplay's begin, and an autoplay track moved up among them is kept as the
album's.

`O` in the queue is Sonora's Reset: the album or playlist it was started
from, back in its own order, with the tracks you took out of it and without
what you queued by hand or autoplay found. What plays goes on playing.
Shuffled, it is shuffled anew. The tracks taken out can be brought back until
the app is closed or signs in again, to this service or another.

The keyboard's media keys work too — play/pause, next, previous — and they
reach the app whether or not the terminal has focus, since the desktop
delivers them rather than the terminal. The desktop's player can also move
the song to another place, and on Linux set the volume, shuffle and repeat.

## Settings

Settings, the last nav entry, edits `config.toml` in place, row by row: the service, the
sound, the content filters, the look, which lyrics go first and how they are romanised, the proxy, the scrobbling accounts and whether the
service's plays go to them, the Discord application, the Subsonic and Jellyfin servers
and the music folders. `h`/`l` step a value, Enter opens a box on a text row and
saves on Enter, `x` drops the last music folder, or forgets Last.fm on its account row. A secret is drawn as dots
and never shown back. What something reads live follows at once: the
colours, the scrobblers (linked again, through the browser where needed),
the Discord presence, the library of local files. A service or an output
stepped to waits for Enter: until then nothing is written, and leaving its
row puts it back on the one in use.

Only the values that change are rewritten, a list as a whole: your comments,
and the lines you edit while the app runs, stay as they are, to be read at
the next start. A scrobbler taken out goes with the comment above it. A file
left broken by hand is not written to, and the status line names the line to
fix.

## Content

```toml
[playback]
explicit = true   # false: tracks marked explicit do not play
ai = true         # false: songs marked as made by AI leave the queue, radios and autoplay
sponsorblock = false  # true: on YouTube Music, jump over what SponsorBlock marks
```

With `sponsorblock` on, a YouTube Music video jumps over the sections
[SponsorBlock](https://sponsor.ajay.app)'s listeners marked as a sponsor,
self-promotion or talk between the music, and the status line says where it
landed. Each video played is looked up there, by the first four digits of
its id's hash; off, nothing is sent. A section marked on a cut of another
length is left alone.

With `ai` off, the songs the service marks as made by AI leave what is still
to come in the queue, a hundred songs ahead at a time, and the radios and
autoplay leave them out, reading on past a stretch of nothing else. TIDAL,
Spotify and Deezer mark them themselves; on Apple Music and YouTube Music
they are the artists and channels community lists name, downloaded from
GitHub. A song you start yourself still plays, and turning `ai` back on
brings nothing back. SoundCloud, servers of your own and local files mark
nothing.

## Sound

The rows the engine reads, all written to the config:

```toml
[audio]
quality = "HI_RES_LOSSLESS"   # or LOSSLESS, HIGH, LOW: the best to ask the service for
volume = 1.0            # from 0.0 to 1.0
normalisation = false   # bring every track to one level, from the service's own measure
gapless = true          # line the next track up behind this one
equalizer = "off"       # or flat, rock, pop, jazz, classical, electronic, acoustic,
                        # vocal, bass-boost, bass-reducer, treble-boost, loudness
limiter = false         # with the equaliser on, turn peaks down instead of clipping them
output = ""             # empty for the system's default, or an id the Output row picks
match_rate = false      # follow each track's sample rate, on a direct output or a Linux sound server
```

The volume moves with `+` and `-` from any view, and with `h` and `l` on its
row of Settings. The equaliser changes as you step through the presets. A
preset that boosts can push the loudest peaks past full scale, where they
clip; with the Limiter row on, they are turned down instead, at once.

**Bit-perfect.** The Output row lists every output the system offers, `h`
and `l` to pick and Enter to play on it. One marked `direct` is played on past
the sound server and taken from every other app while it plays: on macOS
through CoreAudio's hog mode, on Windows in WASAPI's exclusive mode, on Linux
as the sound card's own ALSA device.
With Match sample rate on, a direct output switches to each track's own rate,
so nothing resamples it on the way to the DAC, and back to its own when you
quit. For the samples to reach it untouched, keep the volume full and the
equaliser and normalisation off. The row also works through PipeWire and
PulseAudio: each track is handed to the sound server at its own rate, which
the server may still convert. Either way there is a short gap when the rate
changes. Elsewhere a shared output leaves it without effect.

On Linux, a volume mixer lists the stream under the song playing, as
`sonora-tui · Title - Artist`.

## Lyrics

`L` opens them over the main pane, or in Zen beside the cover — in its place
on a terminal under 80 columns wide. Synced lyrics follow the position, the
line being sung in the middle, and three dots that light one by one where
nothing is sung for five seconds or more, the end of the song included; plain
ones are a page to scroll.
Where the sheet tells two singers apart, the first is on the left and the one
who answers on the right, and the backing vocals are under the line they are
sung over, lit as they sing.
They come from the sources sonora asks — the file's own tags, YouTube Music, lrc.red,
Unison, LRCLIB, Kugou, NetEase, Genius, and the service you are signed in to
where it keeps lyrics of its own: Spotify, Subsonic, Jellyfin or Plex — ranked its
way: timed word by word over timed by line over plain, then the source Sonora
prefers, then a close match over a loose one. `prefer`, or Lyrics first in
Settings, puts those that tell two singers apart ahead instead, or leaves it
to the order of the sources among the synced ones. The first synced sheet found
shows at once, and the best takes its place as soon as no source still
answering could beat it, or once all have; one that takes more than fifteen
seconds is left out. A source with nothing under a title that carries its
version, or under several artists, is asked once more by the song's name and
its first artist alone. A track that carries its ISRC, from the service or from a
file's tags, is asked by it at lrc.red and Unison as well: a sheet listed there
under another name, a translated title for one, is still its own. The song a
radio station says it plays, when it names its artist too, gets its words as a
page to scroll, once every source has answered: nothing tells how far into the
song the stream is. Under them, where they came from, linked where the source
asks for it, who wrote them, and who submitted them to Unison.

A line in another writing system has how it is read in Latin letters under
it, muted: a romanisation worked out on your machine, as Sonora's is.
Japanese, Chinese and Korean are romanised unless told otherwise. Settings ›
Lyrics picks the writing systems, turns the romanisation off, or makes it
the line with the original under it, and what is on screen follows at once;
so does the config:

```toml
[lyrics]
prefer = "word-synced"         # "duets" or "source-order"
romanized = true               # false: the lyrics as they are written, alone
romanized_first = false        # true: the romanisation as the line, the original under it
romanization.japanese = true   # the writing systems romanised
romanization.chinese = true
romanization.korean = true
romanization.cyrillic = false
romanization.greek = false
romanization.arabic = false
romanization.other = false     # any other: Hebrew, Thai, Devanagari…
```

## Comments

On YouTube Music and SoundCloud, `W` opens what listeners wrote about
the song playing, in the order the service ranks them: who wrote each,
the artist's own marked, how long ago, how many liked it, whether the
artist did, and how many replied. They are read a page at a time as the
cursor nears the end of what is in hand, and the lyrics and the comments
take turns over the main pane. `l` shows the replies to the comment
picked under it, and more of them when they show already; `h` hides
them. SoundCloud lists the replies among the comments, so they come with
them. A comment or a reply that runs past four rows of the pane is cut
there, as in Sonora: `m` on it reads it in full, and cuts it again. `j`
reads on down one taller than the pane, a row at a time, before it goes
to the next, and `k` back up. A comment left at a moment of the song
says when, and `Enter` on
it plays the song from there. While the pane is open, those comments pop
up at its foot as playback passes them, as in Sonora: the first three of
each stretch of two seconds, three at most at once, for five seconds
each, and a jump along the song takes them down. A pop-up shows two
lines of what its comment says, and they keep to the lowest third of the
pane, the newest first: on a short pane that one stands alone. `@` on a
comment or a reply shuts the pane for the page of whoever wrote it, as
their name leads there in Sonora.

## Scrobbling

Name a service in the config and listens go to it: what is playing now,
from where it is as it starts, resumes or moves, and taken back once the
music pauses or stops, and
each track once half its length or four minutes of it have been heard,
seeks left out, as the services themselves count it. `percent` and `four_minutes` below ask for more of a
track, and the server it came from counts its plays by the same rule. The
length is the stream's own when it says it, and a track whose stream broke
off counts by what was heard of it.

```toml
[scrobble]
listenbrainz = "the user token from listenbrainz.org/settings"
listenbrainz_server = "https://lb.example.org"   # your own, or multi-scrobbler; leave out for listenbrainz.org
lastfm = {}   # no API key needed; or { key = "an API key", secret = "its secret" } of your own, from last.fm/api/account/create
librefm = true
maloja = { url = "https://maloja.example.org", key = "an API key" }
tealfm = { handle = "you.bsky.social", password = "an app password" }   # from bsky.app/settings/app-passwords
percent = 80          # of a track, from 50 to 100, before it counts; half if left out
four_minutes = false  # whether four minutes count a long track anyway; they do if left out
favourites = ["lastfm", "librefm", "listenbrainz"]   # which of the three love there the tracks you favourite here; none if left out
skip_providers = ["tidal"]   # as [provider] kind names them: services whose plays stay out, as one that scrobbles to Last.fm itself; local files always go
```

Last.fm and Libre.fm approve the account in the browser, once, at the first
start after, and Last.fm again once its key or secret changes, or is taken
out. Last.fm needs no API key: `lastfm = {}`, or Enter on its account row in
Settings, links it as Sonora does. A key and secret of your own are used
instead; one without the other links nothing. The linked
accounts are kept in `scrobble.json` beside the config, mode `0600`. A listen
a service has not taken yet waits in
`scrobble-backlog.json` beside it, oldest first and up to two hundred a
service, and goes out with the next one, or on the next start once the
accounts are linked: one earned offline, or still going out when the app
quit, is filed later rather than lost. When a service answers but takes
none, the status line says so once, and its row in Settings says why, in its
words, until it takes one: ListenBrainz does so to an account whose e-mail
address is not verified. One that cannot be reached only leaves a line in
the log, and so does a server of your own whose address redirects to
another host: a listen carries the key, and goes no further than the
address given. A second copy of the app open at the same time keeps its
own in memory, so the two never send the same listen.

Last.fm, Libre.fm and ListenBrainz also keep the tracks you love. Named in
`favourites`, or switched on in Settings, each is told when you make a track
a favourite here, and when you take it out. The tracks that are favourites
already are not sent. A change one of them could not take is tried again for
some twenty minutes, in memory alone: quit before, and it is lost. One it
refuses is left out, with a line in the log. ListenBrainz loves a track by
its MusicBrainz id, looked up first: one MusicBrainz does not know is not
shared.
Taking an account out in Settings, or changing its key, token or server,
stops the sharing until it is asked for again: the next account may be
someone else's.

teal.fm reads the listens from your Bluesky or other atproto account, so
the app writes them there itself, signed in with the handle (or the DID)
and an app password. Make one for this rather than giving your own: it sits
in the config, and can be revoked on its own.

ListenBrainz and teal.fm listens are looked up on MusicBrainz before they
go, by the track's ISRC or else its artist and title, so they carry its
recording, release and artist ids. Each track played is asked of
musicbrainz.org, with a ListenBrainz server of your own too.
A ListenBrainz listen also names every artist credited, the track and
disc numbers, and, for a song with a page of its own on Spotify, TIDAL,
Apple Music, Deezer or YouTube Music, that service and the link to it.

The service a track comes from hears of it too, with nothing to set, and
each by what it takes:

- Plex is told when a track plays, pauses, seeks and stops, for its now
  playing, and each listen that counts by the rule above, for its play
  counts.
- Jellyfin is told the same moves, and counts plays itself from the stops.
- A Subsonic server shows each track that starts as playing now, and counts
  each listen that counts by the rule above. One with the `playbackReport`
  extension is also told of pauses, seeks and stops.
- Apple Music is told each track that starts, for the account's recently
  played.
- SoundCloud and YouTube Music are told each track that starts, for the
  account's history; YouTube Music as a guest is told nothing.
- Spotify is told, as a track is left, how long it was heard and which
  playlist or album it was played from, for the account's recently played.
- TIDAL is told, as a track heard for thirty seconds or to its end is
  left, when and where in it playback began, paused, jumped and ended, for
  the account's recently played and its history.
- Deezer is told, as a track heard for thirty seconds or to its end is
  left, how long it was heard and which album or playlist it was played
  from, for the account's history, its recaps and its recommendations.

A server that cannot be reached only leaves a line in the log; the music
goes on.

## Discord

What is playing, on your Discord profile, with the album art and a clock
that counts down the track. The name shown beside it is a Discord
application's, so register one at discord.com/developers — any name you
like — and give the config its id:

```toml
[discord]
application_id = "1234567890123456789"
name = "app"           # what follows "Listening to": app, service, music,
                       # title, artist, album-artist or artist-title
display = "name"       # member list: name, artist or title
show_paused = false    # keep the status up, its clock stopped, while paused
hide_details = false   # say only "Listening to music", since you began
show_album = true      # name the album under the artists
badge = "off"          # the small picture: off, service, artist or app
service_button = true  # a button that opens the song on sono.rs
app_button = true      # a button that opens sonora-tui's page
local_artwork = true   # look a file's tags up for its cover
```

`name`, Settings › Status name, is what the profile card calls the status
after "Listening to": the application's own name, the service the song
came from, Music, or the song's title, artists, album artist, or artists
and title. Where the song names none of those, it says Music.

`display`, Settings › Member list, is what friends see under your name in
the member list: the status name, the artist or the title. With
`hide_details` on, the status name is used, and a name that would give the
track away gives way to the application's. The profile card is the same
whichever is picked.

The art is the service's own only where anyone may fetch it, as on
Spotify, Deezer, Apple Music and SoundCloud: a server's cover address
carries what signs in to it, and a file's means nothing to Discord.
Otherwise the album is looked up by name on Deezer, then iTunes, then
MusicBrainz, as Sonora does, and the status shows the cover found, or none
when no catalogue names that artist and album. A file's artist and album
are looked up too, unless `local_artwork` is off (Settings › Covers of
local files); one whose tags name its MusicBrainz release, as Picard
writes them, shows that very release's cover from the Cover Art Archive,
or its release group's, and is searched by name only when the archive has
neither.

`badge`, Settings › Badge, is the small picture on the cover: the
service's icon, the first credited artist's picture, or sonora-tui's.
Icons are what you upload to your application on the Developer Portal,
under Rich Presence › Art Assets, keyed by the service's name: `tidal`,
`spotify`, `deezer`, `apple`, `youtube`, `soundcloud`, `subsonic`,
`jellyfin`, `plex`, `local` for files, and `sonora-tui`. The artist's
picture is the service's own, only where anyone may fetch it as with the
covers above; elsewhere, while it is asked for, and with `hide_details`,
the service's icon stands in.

The buttons, Settings › Open on sono.rs button and Get sonora-tui button,
are for your friends: Discord never shows you your own. The first opens the
song's page on sono.rs, Sonora's link service, where each of them picks the
service they listen on; nothing is sent there until one of them opens it.
Only a song of a public streaming service has one: a file, a station, a
server's song or a hidden one gets none.

On a public streaming service, the title, the artists and the cover
open the song's, the first artist's and the album's pages; a server's
pages, a file and a hidden song link nowhere.

Discord not running is not an error: it is tried again a little later.

## Sonora Sessions

`U` starts a Session, or joins one by the six-digit code a friend read
out. Whatever anyone in it plays, pauses or seeks to then plays the same
for everyone, in step to a fraction of a second, and its queue is
everyone's queue. The songs autoplay finds are shared only as they play:
each app keeps its own behind that queue, and the host's go on for
everyone once it has played out. Each member listens on the service they
are signed in to: a song from another service, or from a friend's own
Plex, Jellyfin or Subsonic server, is looked for on yours, by its ISRC
or its title, artists and length, and one yours lacks holds playback
here until the Session moves on. Local files are not shared: changing
Service to them leaves the Session, and ends it for everyone when you
host it, as changing to any other service does until someone in it listens
on a second one. A radio station of your own network, or one whose address
carries a name and password, is not shared either: it plays here alone,
and one waiting in your queue is left there, behind the Session's songs,
when the Session's queue changes. One a member shares all the same is
not played here, and holds playback until the Session moves on.

Sessions go through Sonora's own server. To use one of your own, name it
in Settings or in the config; `SONORA_SESSION_SERVER` in the environment
wins over both. Settings keeps one only once `/health` on its host answers
as a Sessions server does; the config takes any address:

```toml
[sessions]
server = "wss://sessions.example.com"   # empty: Sonora's
```

## Themes

Seven are built in, each taken from the values its own project publishes:

| `theme = ` | |
|---|---|
| `default` | TIDAL's own colours |
| `catppuccin` | Catppuccin Mocha |
| `gruvbox` | Gruvbox dark |
| `tokyonight` | Tokyo Night Storm |
| `nord` | Nord |
| `dracula` | Dracula |
| `solarized` | Solarized dark |

```toml
[ui]
theme = "catppuccin"
```

Any colour can be set by hand, and wins over whichever theme is named:

```toml
[ui]
theme = "catppuccin"

[ui.colors]
accent = "#f5c2e7"
selection = "#585b70"
```

The eleven names are `accent`, `text`, `dim`, `heading`, `surface`,
`selection`, `quality`, `track`, `placeholder`, `border` and `on_accent`.
Values are `#rrggbb`, with the `#` optional.

A line that cannot be read is skipped, not fatal. A misspelt colour name or a
value that is not `#rrggbb` leaves that one colour as the theme had it, keeps
the rest, and says what went wrong in the status bar and the log. An unknown
theme name falls back to `default` the same way. The app always starts.

Named themes are drawn in truecolor; `default` falls back to 256 colours where
the terminal cannot do better.

```toml
[ui]
nerd_font = false   # plain glyphs for the icons, for a font that is not a Nerd Font;
                    # on by default, since a terminal cannot be asked
halfblocks = true   # covers as half blocks, for a terminal that claims an image
                    # protocol and draws it wrong; read at start
notifications = true   # a desktop notification when a track starts; off by default
```

The notification names the track, the artist and the album; "Notify on
track change" in Settings is the same key. On Linux and Windows the cover
is beside them, written as one file that each track writes over, to
`$XDG_RUNTIME_DIR` on Linux and to the temporary folder on Windows, and on
Linux each notification replaces the last. On
macOS the system shows none from a program that is not an application, so
it is sent through one that is. With
[terminal-notifier](https://github.com/julienXX/terminal-notifier)
installed (`brew install terminal-notifier`) it has the cover and replaces
the last; allow its notifications the first time macOS asks, or in System
Settings. Without it, or while it is not allowed, the notification goes
through AppleScript: no cover, and shown under Script Editor's name.

## Proxy

```toml
[network]
proxy = "socks5h://127.0.0.1:1080"   # empty: none
no_proxy = "localhost,192.168.0.0/16,music.example"   # optional, see below
```

The requests to the services go through it: the catalogue, the covers, the
lyrics and the audio. It takes `socks5h`, `socks5`, `socks4a`, `socks4`,
`http` and `https`; a user name and password go in the address
(`socks5h://user:password@host:1080`), and are then in `config.toml` as
written. With `socks5h` and `socks4a` the proxy looks the names up too;
with `socks5` and `socks4` this machine does first. The Proxy row in
Settings writes the same key, and draws the password as dots. It is read
at the start, so a change waits for the next one, and an address that is
not one stops the start rather than let the requests leave directly.

It is handed on as `ALL_PROXY`, `HTTPS_PROXY` and `HTTP_PROXY`, over
whatever the shell had set, and the programs the app starts inherit them.
`NO_PROXY` is set too: this machine and the private ranges (`10.0.0.0/8`,
`172.16.0.0/12`, `192.168.0.0/16`) are reached directly, so a Subsonic,
Jellyfin or Maloja server at home still answers. `no_proxy` replaces that
list with its own, written as `NO_PROXY` is: names, addresses and ranges
with commas between. Left empty (`no_proxy = ""`), nothing is exempt, this
machine included. It has no row in Settings.

What does not go through it:

- **Spotify's connection to its access point and its remote control.**
  They are sockets of their own and are not handed this proxy. Its sign-in
  and the catalogue pages asked over HTTP do go through.
- **Jellyfin's remote control**, a WebSocket of its own. The library and
  the audio do go through.
- **The sign-in windows** of Apple Music, Deezer, SoundCloud and YouTube
  Music, which are the system's browser engine and follow the system's
  proxy settings. So with a proxy set they do not open on their own: the
  sign-in starts at the box the cookies are pasted in, and Enter on it,
  empty, opens the window for whoever wants it anyway.
- **SoundCloud's check window**, the same engine. With a proxy set it does
  not open, and what SoundCloud stops for a check fails, saying so.
- **The browser**, where Plex is signed in to. With a proxy set, its page
  on plex.tv is shown on the sign-in screen rather than opened, to open in
  a browser that goes through the proxy.

## Where things live

| What | Linux | macOS | Windows |
|---|---|---|---|
| Config | `~/.config/sonora-tui/config.toml`, mode `0600` | `~/Library/Application Support/sonora-tui/config.toml`, mode `0600` | `%APPDATA%\sonora-tui\config\config.toml`, under your profile's own access rules |
| Service sessions | `~/.local/share/sonora/accounts`, mode `0600` | `~/Library/Application Support/sonora/accounts`, mode `0600` | `%LOCALAPPDATA%\sonora\accounts`, under your profile's own access rules |
| Scrobbling accounts | `scrobble.json` alongside the config, mode `0600` | same | `scrobble.json` alongside the config, under your profile's own access rules |
| Listens not sent yet | `scrobble-backlog.json` alongside the config, mode `0600` | same | `scrobble-backlog.json` alongside the config, under your profile's own access rules |
| How the views were left: list or covers (`v`), each list's sort (`O`, `I`), the tag form's Keep file date | `state.json` alongside the config | same | same |
| How often each song was played, for its page | `plays.json` alongside the config | same | same |
| What has been played here (`H`) | `~/.cache/sonora-tui/history.json`, mode `0600` | `~/Library/Caches/sonora-tui/history.json`, mode `0600` | `%LOCALAPPDATA%\sonora-tui\cache\history.json`, under your profile's own access rules |
| The queue of each account, a file each, and where the music was in it | `~/.cache/sonora-tui/queue.*.json`, mode `0600` | `~/Library/Caches/sonora-tui/queue.*.json`, mode `0600` | `%LOCALAPPDATA%\sonora-tui\cache\queue.*.json`, under your profile's own access rules |
| Local-files index, Widevine module | under the cache directory | same | same |
| Log | `~/.cache/sonora-tui/sonora-tui.log`, mode `0600` | `~/Library/Caches/sonora-tui/sonora-tui.log`, mode `0600` | `%LOCALAPPDATA%\sonora-tui\cache\sonora-tui.log`, under your profile's own access rules |

The history and the queue files name the covers on a Subsonic or Plex server
without what signs in to it, as Sonora's history does. That is kept with the
account's session and goes with it: signed out of, the covers of what was
played there come back once you are signed in again, as one of those songs is
read from the server then.

The sessions are kept by sonora's own credential store, where the Sonora
desktop app keeps its: signed in to a service in one, you are signed in to
it in the other. Where one renews a session the other still uses, as
Spotify's is, sonora-tui opens its own again by itself, with its queue and
the song playing. A TIDAL session an earlier version kept beside the config
is moved there on the first start.

A config or a cache left by ratidal, this app's earlier name, is moved
under the new name on the first start.

`config.toml` holds what you set, in Settings or by hand; `state.json`
holds how you left the views, so leaving one a way or another never
rewrites `config.toml`. A `list_view` or `keep_tag_dates` an earlier version wrote into
`config.toml` is read into `state.json` on the first start, and does nothing after that.

On Linux and macOS, the config, the history and the log are given mode
`0600` again at each start, so one made in an editor, or left by an older
version, does not stay readable by the machine's other accounts. The log is
added to and never emptied: if you ran a version up to v0.39.0 with
`RUST_LOG=debug`, delete it, as it has what you typed into the sign-in boxes
and Settings, passwords included.

## Known limits

- **One service at a time.** Switching signs out of the view, not of the
  account: each service keeps its session.
- **Bit-perfect only on a direct output.** A shared one, the default, runs at
  the rate the system gives it, so content may be resampled to it, also by
  PipeWire or PulseAudio with Match sample rate on. The quality badge reports
  what the service delivered, not what reached the speakers.
- **No videos.** This plays audio, so the video rows on genre pages are left
  out.
- **A card's year is what the service sends.** Spotify and YouTube Music
  send none on their home shelves, so their album cards there have no year;
  the album page and the Albums view do.

## Contributing

How the crate is laid out, what the test suites cover, and the rules the build
enforces: [CONTRIBUTING.md](CONTRIBUTING.md).

## Acknowledgements

- **[sonora](https://github.com/sonorahq/sonora)** — the services, the
  engine, the lyrics and the scrobblers. This is a terminal front for its
  `music` crate.
- **[ratatui](https://github.com/ratatui/ratatui)** and
  **[ratatui-image](https://github.com/ratatui/ratatui-image)** — the terminal
  UI and the cover art.
- **[spotify-player](https://github.com/aome510/spotify-player)** — how a
  network-backed ratatui app is put together.
- **[rmpc](https://github.com/mierak/rmpc)** — the single-flight image-encoding
  pattern.

## Licence

GPL-3.0-or-later, like sonora whose `music` crate it links — see
[LICENSE](LICENSE). The crate is a git dependency pinned to a commit:
sonora does not publish it, which is also why this build is not on
crates.io.
