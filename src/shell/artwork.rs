//! Cover art, fetched as it is drawn and cached.
//!
//! Detection happens once at startup: kitty, iTerm2 and sixel give real
//! images, and everything else falls back to half blocks — each cell carrying
//! two pixels through its foreground and background colour. That fallback is
//! why the layout never assumes an image is available: on Alacritty and the
//! VTE terminals, blocks are all anyone will ever see.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use ratatui::layout::{Position, Rect, Size};
use ratatui::Frame;
use ratatui_image::picker::Picker;
use ratatui_image::protocol::Protocol;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::Instant;

/// How a cover is drawn. An artist avatar is a circle in the web client, and
/// a square photo in a row of circles is the thing people notice first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Shape {
    #[default]
    Square,
    Round,
}

/// A cover that finished downloading and decoding.
pub struct Loaded {
    pub url: String,
    pub shape: Shape,
    decoded: Option<Ready>,
}

impl std::fmt::Debug for Loaded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Loaded")
            .field("url", &self.url)
            .field("decoded", &self.decoded.is_some())
            .finish()
    }
}

enum Entry {
    /// A request is in flight; do not start another for the same URL.
    Loading {
        /// Alone in a set, which stops it once the entry is let go of.
        _task: tokio::task::JoinSet<()>,
        /// The last frame that drew it.
        drawn: usize,
        /// How long to leave the cover alone should it fail.
        wait: Duration,
    },
    Ready(Ready),
    /// The fetch or the decode failed. Remembered so we do not retry it every
    /// frame — at ~30fps a failing URL would otherwise hammer the network —
    /// but only once `wait` has passed.
    Failed {
        at: Instant,
        wait: Duration,
    },
}

/// How long a cover that failed is left alone: one still on screen by then
/// is asked for again, as the network may only have dropped for a moment.
/// Twice as long each time it fails again, up to ten times that: some never
/// come, and a page can stay open all day.
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// A cover ready to draw, whole or cut off at the fold.
struct Ready {
    /// One encoding per area the cover is drawn whole in, oldest first.
    ///
    /// One would re-encode whenever the area changed, and one cover is
    /// often on screen at two sizes at once: an album's card and the top
    /// tracks beside it. Kitty draws every placement of an id with the
    /// image last sent under it, so a shared encoding showed the tracks a
    /// corner of the card's picture, or the card a stamp of the tracks'.
    whole: Vec<(Size, Protocol)>,
    /// The picture the encodings are made from. It is held once: those the
    /// library resizes by itself each keep a copy of it.
    image: image::DynamicImage,
    /// The cut encoding and the area it was made for. A view has one row at
    /// the fold and one card at the right-hand edge, so this is at most one
    /// extra encoding per cover.
    cut: Option<(Size, Protocol)>,
    /// The last frame it was on screen in, be it under a message.
    drawn: usize,
}

/// How many sizes of one cover keep their encoding: the card, the track
/// row, the header and the now-playing bar. Past that the oldest is
/// dropped, and a resized terminal does not keep stale ones forever.
const WHOLE_SIZES: usize = 4;

/// What the covers held may take in memory: a hundred and fifty or so of 640
/// pixels, a few pages of a grid, but under forty of the largest. Past that,
/// as each comes, the ones drawn longest ago are let go of: held until the
/// app quit, those of a library scrolled through came to gigabytes.
const HELD_BYTES: usize = 256 << 20;

impl Ready {
    fn new(image: image::DynamicImage) -> Self {
        Self {
            whole: Vec::new(),
            image,
            cut: None,
            drawn: 0,
        }
    }

    /// About what this cover takes in memory: its picture, and its encodings,
    /// which for one of 320 pixels take as much again. Each is counted as
    /// kitty is sent it, four bytes a pixel in base64; the other protocols
    /// take less.
    fn bytes(&self, cell: ratatui_image::FontSize) -> usize {
        let encodings = self.whole.iter().chain(&self.cut);
        let cells: u32 = encodings.map(|(_, encoded)| encoded.size().area()).sum();
        let pixels = cells as usize * usize::from(cell.width) * usize::from(cell.height);
        self.image.as_bytes().len() + pixels * 4 * 4 / 3
    }

    /// The encoding that draws this cover whole into `area`, made the first
    /// time the cover is drawn at that size.
    fn whole(&mut self, area: Size, picker: &Picker) -> Option<&Protocol> {
        let i = match self.whole.iter().position(|(size, _)| *size == area) {
            Some(i) => i,
            None => {
                let encoded = self.encoded(area, area, picker)?;
                if self.whole.len() == WHOLE_SIZES {
                    self.whole.remove(0);
                }
                self.whole.push((area, encoded));
                self.whole.len() - 1
            }
        };
        Some(&self.whole[i].1)
    }

    /// The encoding for this cover shown `rows` deep where a whole row would
    /// have given it `whole`.
    ///
    /// `cols` by `rows` is the area to draw into; `whole` is the square the
    /// cover would have filled had it been given a whole card. Either side
    /// can be short of it: a row at the bottom of a grid is cut in height,
    /// the last card of a carousel is cut in width.
    fn cut(&mut self, rows: u16, cols: u16, whole: Size, picker: &Picker) -> Option<&Protocol> {
        let want = Size::new(cols, rows);
        if self.cut.as_ref().map(|(size, _)| *size) != Some(want) {
            self.cut = Some((want, self.encoded(want, whole, picker)?));
        }
        self.cut.as_ref().map(|(_, p)| p)
    }

    /// This cover at the size that fills `whole`, cut to what `area` shows
    /// of it.
    ///
    /// Neither of the library's resize modes cuts it so. `Fit` scales the
    /// entire picture into the rows that are left, which is the miniature
    /// the fold row used to show; `Crop` takes a corner of the *source* at
    /// one pixel per pixel, which is a fragment of the artwork rather than
    /// the top of it. What is wanted is the picture at the size a whole row
    /// would have drawn it, with the bottom cut off — so the pixels are
    /// resized and cut here, and the protocol is handed an image that
    /// already fits the area exactly.
    ///
    /// Fitting the area exactly is not only tidiness: iTerm2 and sixel draw
    /// nothing at all when the encoding is larger than the area they are
    /// given, so an encoding that overhangs does not clip, it disappears.
    fn encoded(&self, area: Size, whole: Size, picker: &Picker) -> Option<Protocol> {
        let cell = picker.font_size();
        // The cells the whole cover fills: a square in a column wider than
        // it is tall stops short of the column's edge. Encoded to the full
        // width instead, a cut one stretched the picture over the spare
        // column and the cut row's artwork sat to the right of the rows
        // above it.
        let fitted = cover_resize().size_for(&self.image, cell, whole);
        let keep = Size::new(area.width.min(fitted.width), area.height.min(fitted.height));
        if keep.width == 0 || keep.height == 0 || cell.width == 0 || cell.height == 0 {
            return None;
        }
        let scaled = cover_resize().resize(&self.image, cell, fitted, None);
        let cut = scaled.crop_imm(
            0,
            0,
            u32::from(keep.width) * u32::from(cell.width),
            u32::from(keep.height) * u32::from(cell.height),
        );
        // `new_protocol` leaves an image that already matches the area
        // alone: the resize it would do is the one just done by hand.
        picker
            .new_protocol(cut, keep, ratatui_image::Resize::Fit(None))
            .ok()
    }

    /// Draw this cover into `area`, cut where that is short of `whole`.
    ///
    /// Returns the square a round one's circle is cut from: `whole` for a
    /// cut cover, whose circle goes on past the area, and what the library
    /// fills otherwise, as a picture keeps its proportions and can stop
    /// short of the area. Nothing when it could not be encoded.
    fn draw(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        whole: Size,
        picker: &Picker,
    ) -> Option<Size> {
        let cut = area.height < whole.height || area.width < whole.width;
        let encoded = match cut {
            true => self.cut(area.height, area.width, whole, picker)?,
            false => self.whole(area.into(), picker)?,
        };
        frame.render_widget(ratatui_image::Image::new(encoded), area);
        Some(if cut { whole } else { encoded.size() })
    }
}

impl std::fmt::Debug for Artwork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Artwork")
            .field("cached", &self.cache.len())
            .field("protocol", &self.picker.protocol_type())
            .finish()
    }
}

/// A cover and where it is drawn: its address, its shape, the area it is
/// given, the size it would be drawn whole at and the window, which is wiped
/// when it changes size.
type Place = (String, Shape, Rect, Size, Rect);

pub struct Artwork {
    cache: HashMap<(String, Shape), Entry>,
    picker: Picker,
    tx: UnboundedSender<Loaded>,
    /// The cover Zen shows, by its address, and the larger pictures of it,
    /// best first: none until they were looked up. Those of one cover only,
    /// as each is several megabytes once decoded and no other view draws
    /// them.
    larger: Option<(String, Vec<String>)>,
    /// The last frame a cover was on screen in, by ratatui's count: those
    /// that were in it still are.
    frame: usize,
    /// The part last shown of a cover at the fold, by the size of the whole.
    folds: HashMap<Size, Size>,
    /// Where a message is drawn over the page in this frame.
    pub covered: Rect,
    /// The cells a pane or a box over the covers takes in this frame.
    pub taken: HashSet<Position>,
    /// Those it took in the last one.
    was_taken: HashSet<Position>,
    /// The covers drawn in the last frame, and those drawn in this one.
    on_screen: HashSet<Place>,
    drawn: HashSet<Place>,
}

impl Artwork {
    /// Probe the terminal for an image protocol.
    ///
    /// Must run BEFORE raw mode and the alternate screen: the query writes an
    /// escape to stdout and reads the reply from stdin, which the alternate
    /// screen would swallow. `main` calls this and hands the result to `run`.
    pub fn probe() -> Picker {
        // An escape hatch for a terminal whose image support is broken.
        // WezTerm 20240203 answers the capability query saying it speaks
        // iTerm2, then draws the first row's covers in the wrong place --
        // the row is left blank and the page reads as half drawn. The same
        // page is correct on a terminal that draws no images at all, so
        // half blocks are the honest fallback rather than a downgrade.
        //
        // The setting is read straight from the file rather than handed in:
        // this runs before raw mode, which is before `run` has loaded the
        // config, and a terminal that draws covers wrong should not need an
        // environment variable remembered at every launch. The variable is
        // kept for a one-off run without editing the file.
        let by_config = crate::config::Config::load()
            .map(|c| c.ui.halfblocks)
            .unwrap_or(false);
        let by_env = std::env::var("SONORA_TUI_HALFBLOCKS").is_ok_and(|v| v != "0");
        if by_config || by_env {
            tracing::info!(
                "half blocks asked for ({}); covers will not use an image protocol",
                if by_env {
                    "SONORA_TUI_HALFBLOCKS"
                } else {
                    "ui.halfblocks"
                }
            );
            return Picker::halfblocks();
        }
        // Under tmux the query reaches the terminal only with
        // `allow-passthrough` on. Off, tmux drops it, nothing answers, and
        // the library waits out its two seconds before settling on half
        // blocks: they are taken at once instead.
        if std::env::var_os("TMUX").is_some() && !tmux_passes_through() {
            tracing::info!("tmux without allow-passthrough; covers will render as half blocks");
            return Picker::halfblocks();
        }
        match Picker::from_query_stdio() {
            Ok(p) => {
                tracing::info!("terminal image protocol: {:?}", p.protocol_type());
                p
            }
            Err(e) => {
                // The query itself failed: a terminal that answers nothing
                // is no error, and gets half blocks from the library. They
                // are the normal case rather than a degraded one -- most
                // terminals, Alacritty among them, draw no images -- each
                // cell carrying two pixels through its foreground and
                // background colour: coarse, but a picture rather than a
                // grey rectangle.
                tracing::info!("no image protocol ({e}); covers will render as half blocks");
                Picker::halfblocks()
            }
        }
    }

    pub fn with_picker(picker: Picker, tx: UnboundedSender<Loaded>) -> Self {
        Self {
            cache: HashMap::new(),
            picker,
            tx,
            larger: None,
            frame: 0,
            folds: HashMap::new(),
            covered: Rect::ZERO,
            taken: HashSet::new(),
            was_taken: HashSet::new(),
            on_screen: HashSet::new(),
            drawn: HashSet::new(),
        }
    }

    /// A frame starts: the covers of the one before it are on screen.
    pub fn next_frame(&mut self) {
        self.on_screen = std::mem::take(&mut self.drawn);
        self.was_taken = std::mem::take(&mut self.taken);
    }

    /// Whether a box that is still up gave back cells of a cover on screen
    /// in this frame, as one does when it gets smaller. Where a cover is
    /// painted whole from its first cell, the others are never written, and
    /// would go on showing the box. One that closes has every cell written
    /// again already.
    pub fn uncovered(&self) -> bool {
        use ratatui_image::picker::ProtocolType::{Iterm2, Sixel};
        let painted = matches!(self.picker.protocol_type(), Iterm2 | Sixel);
        let given_back = |at| self.was_taken.contains(&at) && !self.taken.contains(&at);
        painted
            && !self.taken.is_empty()
            && (self.drawn.intersection(&self.on_screen))
                .any(|(_, _, area, ..)| area.positions().any(given_back))
    }

    /// Whether the larger pictures of `cover` are still to be looked up: they
    /// are being from then on, and those of the cover before it are let go.
    /// Never in half blocks, too coarse to show the difference.
    pub fn start_larger(&mut self, cover: &str) -> bool {
        let coarse = self.picker.protocol_type() == ratatui_image::picker::ProtocolType::Halfblocks;
        if coarse || self.larger.as_ref().is_some_and(|(of, _)| of == cover) {
            return false;
        }
        let before = self.larger.replace((cover.to_owned(), Vec::new()));
        for url in before.into_iter().flat_map(|(_, urls)| urls) {
            self.cache.remove(&(url, Shape::Square));
        }
        true
    }

    /// The larger pictures of `cover`, best first, unless another cover is
    /// shown by now.
    pub fn larger_found(&mut self, cover: &str, urls: Vec<String>) {
        if let Some((_, larger)) = self.larger.as_mut().filter(|(of, _)| of == cover) {
            *larger = urls;
        }
    }

    /// As [`Self::render_shaped`], from the best of the larger pictures
    /// that is here, and from `url` itself until one is.
    pub fn render_largest(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        url: &str,
        shape: Shape,
    ) -> bool {
        let larger = self.larger.as_ref().filter(|(of, _)| of == url);
        let mut best_first = larger.map_or(Vec::new(), |(_, urls)| urls.clone());
        best_first.push(url.to_owned());
        best_first
            .iter()
            .any(|url| self.render_shaped(frame, area, url, shape))
    }

    /// Draw the cover for `url`, masked to `shape`.
    ///
    /// The same URL can be wanted both ways — an album cover stands in for a
    /// missing artist portrait — so the cache is keyed by shape as well, or
    /// the first view to ask would decide how it looked everywhere.
    ///
    /// Returns false when the caller should draw its own placeholder.
    pub fn render_shaped(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        url: &str,
        shape: Shape,
    ) -> bool {
        if area.width == 0 || area.height == 0 {
            return false;
        }
        // A cover is square, so whichever side of the area is the larger in
        // pixels is the one that was not cut: a grid's bottom row keeps its
        // width and loses height, a carousel's last card keeps its height
        // and loses width. The whole cover is the square that side implies,
        // and an area that is already square is not cut at all.
        let cell = self.picker.font_size();
        let by_width = Size::new(area.width, square_rows(area.width, cell));
        let by_height = Size::new(square_cols(area.height, cell), area.height);
        let whole = if by_width.height >= by_height.height {
            by_width
        } else {
            by_height
        };
        self.render_cut(frame, area, url, shape, whole)
    }

    /// Draw the cover for `url` into `area`, showing only as much of it as
    /// fits when `area` is smaller than `whole`.
    ///
    /// `whole` is the area this cover would have had were it not at the edge
    /// of the pane: a grid's bottom row is short in height, a carousel's
    /// last card is short in width. What is drawn is the top-left of the
    /// cover at the size it would have been, cut — not the whole picture
    /// squeezed into what is left.
    pub fn render_cut(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        url: &str,
        shape: Shape,
        whole: Size,
    ) -> bool {
        if area.width == 0 || area.height == 0 {
            return false;
        }
        self.frame = frame.count();
        let cut = self.cut_of(area.into(), whole);
        self.request_shaped(url, shape, whole, cut);
        let place = (url.to_owned(), shape, area, whole, frame.area());
        if self.gives_way(&place) {
            return false;
        }
        let picker = self.picker.clone();
        let stencil = shape == Shape::Round
            && picker.protocol_type() == ratatui_image::picker::ProtocolType::Halfblocks;
        // What is under the cover before it is drawn: a selected card's
        // band, or nothing. The pixels the stencil takes out show it again,
        // so the band goes round the circle rather than stopping at the
        // square it would have been.
        let under: Vec<ratatui::style::Color> = if stencil {
            let buf = frame.buffer_mut();
            (0..area.height)
                .flat_map(|r| (0..area.width).map(move |c| (c, r)))
                .map(|(c, r)| {
                    buf.cell((area.x + c, area.y + r))
                        .map_or(ratatui::style::Color::Reset, |cell| cell.bg)
                })
                .collect()
        } else {
            Vec::new()
        };
        match self.cache.get_mut(&(url.to_string(), shape)) {
            Some(Entry::Ready(ready)) => {
                let Some(drawn) = ready.draw(frame, area, whole, &picker) else {
                    return false;
                };
                // Half blocks carry no alpha, so the circle is cut out of
                // the cells rather than the pixels: a fixed stencil, the
                // same for every cover of this size.
                if stencil {
                    clear_round_corners(frame.buffer_mut(), area, drawn, &under);
                }
                self.drawn.insert(place);
                true
            }
            _ => false,
        }
    }

    /// What to have encoded of a cover beside the whole of it: the part
    /// `area` shows or, when that is all of it, the part last shown of one as
    /// large at the fold, where scrolling a row at a time may take this one.
    fn cut_of(&mut self, area: Size, whole: Size) -> Option<Size> {
        if area.height < whole.height {
            self.folds.insert(whole, area);
        }
        match area == whole {
            true => self.folds.get(&whole).copied(),
            false => Some(area),
        }
    }

    /// Whether the terminal cannot draw both a cover and what is over part of
    /// it, which is then read over a stand-in.
    fn gives_way(&self, place: &Place) -> bool {
        use ratatui_image::picker::ProtocolType;
        let &(_, _, area, ..) = place;
        let first = area.as_position();
        let taken = |at| self.taken.contains(&at);
        let parted = |row: Rect| {
            row.positions()
                .skip_while(|at| !taken(*at))
                .any(|at| !taken(at))
        };
        match self.picker.protocol_type() {
            // Cells like any other: what is over them takes some of them.
            ProtocolType::Halfblocks => false,
            // The picture is sent in the first. With a box over that one,
            // kitty would never get it, and iTerm2 would have the others
            // left blank by a wipe.
            _ if taken(first) => true,
            // Cells too, but the first of a row alone says which part of the
            // picture it shows, and each of the others goes on from the one
            // on its left: past a box, they would show the top again.
            ProtocolType::Kitty => self.covered.contains(first) || area.rows().any(parted),
            // Painted whole from the first, over the letters. The others are
            // never written, and would keep those of a message once it is
            // gone. Not those of a box, as every cell is written again when
            // one closes: a cover on screen already, which is not painted
            // again, can stay behind it.
            ProtocolType::Iterm2 | ProtocolType::Sixel => {
                let late = !self.on_screen.contains(place);
                self.covered.intersects(area) || (late && area.positions().any(taken))
            }
        }
    }
}

/// Whether the two half-block pixels of cell `(c, r)` are inside the
/// circle inscribed in a square `drawn` cells big, drawn from the origin:
/// the upper, then the lower. A pixel is in when its centre is.
///
/// One stencil for everything round in half blocks -- the covers and the
/// disc that stands in for a missing one -- so the two are the same shape
/// and a card does not change outline when its picture lands.
pub(super) fn round_stencil(drawn: Size, c: u16, r: u16) -> (bool, bool) {
    let (w, h) = (
        f32::from(drawn.width.max(1)),
        f32::from(drawn.height.max(1)),
    );
    let inside = |u: f32, v: f32| (u - 0.5).powi(2) + (v - 0.5).powi(2) <= 0.25;
    let u = (f32::from(c) + 0.5) / w;
    (
        inside(u, (f32::from(r) + 0.25) / h),
        inside(u, (f32::from(r) + 0.75) / h),
    )
}

/// Cut a circle out of a half-block cover: the stencil `round_off` is for
/// the pixel protocols.
///
/// A half block is one cell holding two pixels, the upper in its foreground
/// and the lower in its background. The circle is centred and touches the
/// sides of the square the cover fills, which is `drawn` cells from the
/// top-left of `area`; a pixel is in when its centre is. A cell with both
/// pixels out goes back to what was under it -- `under`, one background
/// per cell of `area`, row by row -- and one with a single pixel out keeps
/// the other over that background. Decided by geometry alone, so every
/// cover of a size gets the same circle.
fn clear_round_corners(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    drawn: Size,
    under: &[ratatui::style::Color],
) {
    if drawn.width == 0 || drawn.height == 0 {
        return;
    }
    for r in 0..area.height {
        for c in 0..area.width {
            let (upper_in, lower_in) = round_stencil(drawn, c, r);
            let (up, lo) = (!upper_in, !lower_in);
            if !up && !lo {
                continue;
            }
            let Some(cell) = buf.cell_mut((area.x + c, area.y + r)) else {
                continue;
            };
            let (upper, lower) = match cell.symbol() {
                "▀" => (cell.fg, cell.bg),
                "▄" => (cell.bg, cell.fg),
                // Two pixels of one colour: the encoder writes a blank on
                // that background.
                " " if cell.bg != ratatui::style::Color::Reset => (cell.bg, cell.bg),
                // Nothing of the cover is here.
                _ => continue,
            };
            let was = under
                .get(usize::from(r) * usize::from(area.width) + usize::from(c))
                .copied()
                .unwrap_or(ratatui::style::Color::Reset);
            cell.reset();
            cell.set_bg(was);
            if up && !lo {
                cell.set_symbol("▄").set_fg(lower);
            } else if lo && !up {
                cell.set_symbol("▀").set_fg(upper);
            }
        }
    }
}

/// Whether this tmux lets an escape sequence through to the terminal.
fn tmux_passes_through() -> bool {
    std::process::Command::new("tmux")
        .args(["show", "-gqv", "allow-passthrough"])
        .output()
        .ok()
        .is_some_and(|out| matches!(String::from_utf8_lossy(&out.stdout).trim(), "on" | "all"))
}

/// How a cover is fitted to its cells.
///
/// `Scale` keeps the image's proportions and, unlike `Fit`, enlarges a
/// picture smaller than its cells: YouTube Music hands its home shelves
/// 60 and 120 pixel thumbnails, which `Fit` left as postage stamps in the
/// corner of the card. Cropping was tried to square up a card's shading and
/// it discards real artwork: the cell area is only square when a cell is
/// exactly twice as tall as it is wide, and on a terminal whose cells are
/// 19x30 it takes 22% off the height of every cover. A margin that is a
/// column out is worth less than that.
fn cover_resize() -> ratatui_image::Resize {
    ratatui_image::Resize::Scale(Some(image::imageops::FilterType::Triangle))
}

/// The URL to fetch for a cover: the same one, asked at a size worth drawing.
///
/// Two hosts encode the size in the URL and hand out the small one. Google's
/// names the thumbnail YouTube Music's own page would draw at that spot --
/// 60 pixels for a row of quick picks. Spotify's names each size by the
/// four hex digits after the kind, and a row carries one of the two small
/// ones: 64 or 300 pixels for an album's cover, 160 or 320 for an artist's
/// portrait. Asking for the large one costs the same request and gives a
/// card that is not a blur. An address that already names a larger one than
/// a card needs is left as it is.
fn sized(url: &str) -> std::borrow::Cow<'_, str> {
    if let Some(rest) = url.strip_prefix("https://i.scdn.co/image/") {
        let large = match rest.get(..16) {
            Some("ab67616d00004851" | "ab67616d00001e02") => "ab67616d0000b273",
            Some("ab6761610000f178" | "ab67616100005174") => "ab6761610000e5eb",
            _ => return url.into(),
        };
        return format!("https://i.scdn.co/image/{large}{}", &rest[16..]).into();
    }
    if !url.contains("googleusercontent.com") {
        return url.into();
    }
    let Some(start) = url.rfind("=w") else {
        return url.into();
    };
    let rest = &url[start + 2..];
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let w = digits(rest);
    if w == 0 || !rest[w..].starts_with("-h") {
        return url.into();
    }
    let h = digits(&rest[w + 2..]);
    if h == 0 || rest[..w].parse::<u32>().is_ok_and(|w| w > 544) {
        return url.into();
    }
    format!("{}=w544-h544{}", &url[..start], &rest[w + 2 + h..]).into()
}

/// The middle square of a picture: a video's 16:9 still is drawn as the
/// square card every other cover gets, rather than as a letterboxed strip.
fn squared(image: image::DynamicImage) -> image::DynamicImage {
    let (w, h) = (image.width(), image.height());
    let side = w.min(h);
    match side == w && side == h {
        true => image,
        false => image.crop_imm((w - side) / 2, (h - side) / 2, side, side),
    }
}

/// The side a square cover is kept at, at most: about what Zen draws it
/// over on the largest screens. An original can be a scan of several
/// thousand pixels, which the render loop would copy and scale at every
/// size it is drawn.
const LARGEST_SIDE: u32 = 1500;

fn capped(image: image::DynamicImage) -> image::DynamicImage {
    if image.width() <= LARGEST_SIDE {
        return image;
    }
    let filter = image::imageops::FilterType::Triangle;
    image.resize(LARGEST_SIDE, LARGEST_SIDE, filter)
}

/// How many rows a square cover `cols` wide fills, at this cell size.
///
/// A cover is square in pixels, not in cells: on a 19x30 cell, eight rows
/// are as tall as thirteen columns are wide. This is what says whether a
/// given area is a whole row or the cut-off one at the fold.
fn square_rows(cols: u16, cell: ratatui_image::FontSize) -> u16 {
    if cell.height == 0 {
        return cols;
    }
    ((cols * cell.width) / cell.height).max(1)
}

/// How many columns a square cover `rows` tall needs — `square_rows` the
/// other way about, for the layout and for a cover cut at the right-hand
/// edge of a carousel rather than at the bottom of a grid.
///
/// Rounded up, and once: with a whole column to spare the cover would be
/// taken for a taller one and lose its bottom row. Held to between one and
/// five columns a row, as a terminal reporting something absurd should get
/// a cover that is merely wrong rather than none, or one that fills the
/// pane.
pub(super) fn square_cols(rows: u16, cell: ratatui_image::FontSize) -> u16 {
    if cell.width == 0 {
        return 2 * rows;
    }
    let cols = rows.saturating_mul(cell.height).div_ceil(cell.width);
    cols.clamp(rows, 5 * rows)
}

/// How many covers are on their way at once: about a page of them, which
/// still comes in one go. A server, or another member of a Session, can name
/// new ones for every frame, each worth a connection and up to
/// [`crate::config::LARGEST_PICTURE`] of memory. A file's is read later, in
/// its turn at decoding.
const AT_ONCE: usize = 32;

impl Artwork {
    /// Start a fetch of this URL in this shape, to be drawn at the size of
    /// `whole` and as `cut` shows it, unless it is here, on its way, or
    /// failed a moment ago. With [`AT_ONCE`] on their way, the next frame
    /// that draws it asks again.
    fn request_shaped(&mut self, url: &str, shape: Shape, whole: Size, cut: Option<Size>) {
        let key = (url.to_string(), shape);
        let wait = match self.cache.get_mut(&key) {
            None => RETRY_AFTER,
            Some(Entry::Failed { at, wait }) if at.elapsed() >= *wait => {
                (*wait * 2).min(RETRY_AFTER * 10)
            }
            Some(Entry::Loading { drawn, .. } | Entry::Ready(Ready { drawn, .. })) => {
                *drawn = self.frame;
                return;
            }
            Some(Entry::Failed { .. }) => return,
        };
        let loading = |entry: &&Entry| matches!(entry, Entry::Loading { .. });
        if self.cache.values().filter(loading).count() >= AT_ONCE {
            // Those the last frame did not draw make room: the covers of a
            // server that never answers would hold up every page after theirs.
            self.cache.retain(|_, entry| match entry {
                Entry::Loading { drawn, .. } => *drawn + 1 >= self.frame,
                _ => true,
            });
            return;
        }
        let picker = self.picker.clone();
        let (url, tx) = (url.to_string(), self.tx.clone());

        let mut task = tokio::task::JoinSet::new();
        task.spawn(async move {
            let decoded = fetch_and_decode(&picker, &url, shape, whole, cut).await;
            if decoded.is_none() {
                tracing::debug!("no cover from {url}");
            }
            let _ = tx.send(Loaded {
                url,
                shape,
                decoded,
            });
        });
        let entry = Entry::Loading {
            _task: task,
            drawn: self.frame,
            wait,
        };
        self.cache.insert(key, entry);
    }

    /// Encode every cover again, so the next frame sends each picture to
    /// the terminal and not only the cells that place it.
    ///
    /// For a terminal that attached to the tmux session after the covers
    /// went out: kitty keeps a picture it was sent, so each is sent once,
    /// and a terminal that was not there then holds none of them.
    pub fn resend(&mut self) {
        for entry in self.cache.values_mut() {
            if let Entry::Ready(ready) = entry {
                ready.whole.clear();
                ready.cut = None;
            }
        }
    }

    /// Take a finished download into the cache, unless the picture was let
    /// go of while it was on its way.
    pub fn insert(&mut self, loaded: Loaded) {
        let key = (loaded.url, loaded.shape);
        let Some(&Entry::Loading { drawn, wait, .. }) = self.cache.get(&key) else {
            return;
        };
        let entry = match loaded.decoded {
            Some(ready) => Entry::Ready(Ready { drawn, ..ready }),
            None => Entry::Failed {
                at: Instant::now(),
                wait,
            },
        };
        self.cache.insert(key, entry);
        self.let_go();
    }

    /// What the covers held take in memory.
    fn held(&self) -> usize {
        let cell = self.picker.font_size();
        let ready = self.cache.values().filter_map(|entry| match entry {
            Entry::Ready(ready) => Some(ready.bytes(cell)),
            _ => None,
        });
        ready.sum()
    }

    /// Let go of the covers drawn longest ago until the others fit in
    /// [`HELD_BYTES`]. One scrolled back to is asked for again, so those on
    /// screen are kept however much they take: the next frame would ask for
    /// them, and each would push another out as it came.
    fn let_go(&mut self) {
        while self.held() > HELD_BYTES {
            let off_screen = self.cache.iter().filter_map(|(key, entry)| match entry {
                Entry::Ready(ready) if ready.drawn != self.frame => Some((ready.drawn, key)),
                _ => None,
            });
            let Some((_, oldest)) = off_screen.min_by_key(|(drawn, _)| *drawn) else {
                return;
            };
            let oldest = oldest.clone();
            self.cache.remove(&oldest);
        }
    }
}

#[cfg(test)]
impl Artwork {
    /// Artwork drawn with `picker` that already holds `image` for `url`.
    pub(crate) fn holding(picker: Picker, url: &str, image: image::DynamicImage) -> Self {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Self::with_picker(picker, tx);
        art.hold(url, image);
        art
    }

    pub(crate) fn hold(&mut self, url: &str, image: image::DynamicImage) {
        self.cache.insert(
            (url.to_owned(), Shape::Square),
            Entry::Ready(Ready::new(image)),
        );
    }
}

/// How long a cover may take to come, as a server can send one slowly for
/// ever: as long as sonora gives one.
const COVER_WAIT: std::time::Duration = std::time::Duration::from_secs(300);

/// The picture at `url`, as it came: an address, asked for at a size worth
/// drawing, or `file://` and a path.
pub async fn cover_bytes(url: &str) -> Option<Vec<u8>> {
    match url.strip_prefix("file://") {
        // The local provider's covers: the file beside the album, or the
        // tag's picture written out to the cache.
        Some(path) => cover_file(path).await,
        None => crate::config::picture(&sized(url), COVER_WAIT).await,
    }
}

/// The most that is read of a cover's file: what the decoder takes of a
/// picture, so none it would have drawn is turned away.
const LARGEST_FILE: u64 = 512 * 1024 * 1024;

/// The file at `path`, read off the runtime's own threads.
async fn cover_file(path: &str) -> Option<Vec<u8>> {
    let path = path.to_owned();
    let read = move || file_within(&path, LARGEST_FILE);
    tokio::task::spawn_blocking(read).await.ok()?
}

/// The file at `path`, unless it holds more than `most` bytes: the file
/// beside an album is whatever its folder holds. A device or a pipe, which
/// says no length and may have no end, is not opened.
fn file_within(path: &str, most: u64) -> Option<Vec<u8>> {
    let told = std::fs::metadata(path).ok()?;
    let fits = told.is_file() && told.len() <= most;
    fits.then(|| std::fs::read(path).ok()).flatten()
}

/// Turns at decoding a cover. Few of them, as a small file can hold a picture
/// of half a gigabyte, the most the decoder takes; a page needs no more, one
/// cover taking a few milliseconds.
static DECODING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

/// The cover at `url`, encoded at the size of `whole` and, where there is
/// one, as `cut` shows it.
async fn fetch_and_decode(
    picker: &Picker,
    url: &str,
    shape: Shape,
    whole: Size,
    cut: Option<Size>,
) -> Option<Ready> {
    // A file is read in its turn, as it can weigh what decoding it takes:
    // a page of them, read whole while they wait, would be held at once.
    let early = match url.starts_with("file://") {
        true => Some(DECODING.acquire().await),
        false => None,
    };
    let bytes = cover_bytes(url).await?;
    let picker = picker.clone();
    let turn = match early {
        Some(turn) => turn,
        None => DECODING.acquire().await,
    };

    // Decoding is CPU-bound and would stall the runtime's worker otherwise.
    tokio::task::spawn_blocking(move || {
        // Until it is over: letting go of the cover does not stop it.
        let _turn = turn;
        let image = capped(squared(image::load_from_memory(&bytes).ok()?));
        let image = match shape {
            Shape::Square => image,
            // Half blocks carry no alpha, and the encoder blends the cleared
            // corners into the edge as black: the circle came out ragged
            // and different for every picture. There the picture stays
            // square and `clear_round_corners` cuts the circle out of the
            // cells afterwards, the same stencil every time.
            Shape::Round
                if picker.protocol_type() == ratatui_image::picker::ProtocolType::Halfblocks =>
            {
                image
            }
            Shape::Round => round_off(image),
        };
        // So is encoding, which the first draw would do on the render loop:
        // a row of covers scrolled into view held up the keys. Any other
        // size the cover is drawn at is still encoded there, once.
        let mut ready = Ready::new(image);
        ready.whole(whole, &picker);
        if let Some(cut) = cut {
            ready.cut(cut.height, cut.width, whole, &picker);
        }
        Some(ready)
    })
    .await
    .ok()?
}

/// Make the corners of a square image transparent, leaving a circle.
///
/// Masking has to happen here rather than over the drawn cells: the image
/// protocols write pixels straight to the terminal, so nothing painted
/// afterwards can cut a shape out of them.
fn round_off(image: image::DynamicImage) -> image::DynamicImage {
    use image::GenericImageView as _;

    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return image;
    }

    let mut rgba = image.to_rgba8();
    let (cx, cy) = ((w as f32 - 1.0) / 2.0, (h as f32 - 1.0) / 2.0);
    let radius = cx.min(cy);

    for (x, y, px) in rgba.enumerate_pixels_mut() {
        let (dx, dy) = (x as f32 - cx, y as f32 - cy);
        let d = (dx * dx + dy * dy).sqrt();
        if d > radius {
            px.0[3] = 0;
        } else if d > radius - 1.0 {
            // One pixel of feathering, so the edge is not a staircase.
            px.0[3] = ((radius - d).clamp(0.0, 1.0) * px.0[3] as f32) as u8;
        }
    }

    image::DynamicImage::ImageRgba8(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_is_never_cropped() {
        // Cropping squares up a card's shading by throwing away artwork.
        // The cell area is only square when a cell is exactly twice as tall
        // as it is wide; on a 19x30 cell it costs 22% of every cover's
        // height, and the round ones came out flattened along the bottom.
        assert!(
            !matches!(cover_resize(), ratatui_image::Resize::Crop(_)),
            "covers keep their proportions"
        );
    }

    #[test]
    fn a_small_cover_fills_its_cells() {
        // YouTube Music's quick picks come as 60 pixel thumbnails. `Fit`
        // drew them at one pixel per pixel, a stamp in the card's corner.
        let tiny = image::DynamicImage::ImageRgb8(image::RgbImage::new(60, 60));
        let cell = ratatui_image::FontSize::from((10, 20));
        let size = cover_resize().size_for(&tiny, cell, Size::new(20, 10));
        assert_eq!(size, Size::new(20, 10));
    }

    #[test]
    fn a_wide_picture_is_cut_to_its_middle_square() {
        let mut img = image::RgbImage::new(160, 90);
        for (x, _, px) in img.enumerate_pixels_mut() {
            *px = image::Rgb([x as u8, 0, 0]);
        }
        let square = squared(image::DynamicImage::ImageRgb8(img));
        assert_eq!((square.width(), square.height()), (90, 90));
        let rgb = square.to_rgb8();
        assert_eq!(
            rgb.get_pixel(0, 0).0[0],
            35,
            "the strip starts 35 pixels in"
        );
        let same = squared(image::DynamicImage::ImageRgb8(image::RgbImage::new(50, 50)));
        assert_eq!((same.width(), same.height()), (50, 50));
    }

    #[tokio::test]
    async fn a_local_cover_is_read_from_disk() {
        // The local provider hands out `file://` URLs, which no HTTP client
        // fetches: the covers came back as failures and the cards stayed
        // blank.
        let dir = std::env::temp_dir().join(format!("sonora-tui-cover-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cover.png");
        image::RgbImage::new(8, 8).save(&path).unwrap();
        let url = format!("file://{}", path.display());
        let decoded = fetch_and_decode(
            &Picker::halfblocks(),
            &url,
            Shape::Square,
            Size::new(16, 8),
            None,
        )
        .await;
        let _ = std::fs::remove_dir_all(&dir);
        assert!(decoded.is_some());
    }

    #[tokio::test]
    async fn an_original_larger_than_any_screen_shows_is_scaled_down_as_it_is_read() {
        // A server hands out the picture as it was scanned: held whole, it
        // is tens of megabytes, scaled again at every size it is drawn.
        let dir = std::env::temp_dir().join(format!("sonora-tui-original-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut sides = Vec::new();
        for (name, w, h) in [("scan", 1700, 1600), ("large", 1280, 1280)] {
            let path = dir.join(format!("{name}.png"));
            image::RgbImage::new(w, h).save(&path).unwrap();
            let url = format!("file://{}", path.display());
            let (picker, card) = (Picker::halfblocks(), Size::new(16, 8));
            let decoded = fetch_and_decode(&picker, &url, Shape::Square, card, None).await;
            let image = decoded.expect("read").image;
            sides.push((image.width(), image.height()));
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(sides, [(1500, 1500), (1280, 1280)]);
    }

    #[test]
    fn a_cover_file_larger_than_any_picture_drawn_is_not_read() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-heavy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cover.jpg");
        std::fs::write(&path, [7; 1000]).unwrap();
        let path = path.to_str().expect("a path");
        let read = |most| file_within(path, most).map(|bytes| bytes.len());
        let read = [1000, 999].map(read);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read, [Some(1000), None]);
        // A device says no length, and some never end: none is opened.
        #[cfg(unix)]
        assert_eq!(file_within("/dev/null", 1000), None);
    }

    #[tokio::test]
    async fn a_cover_file_is_read_as_it_is() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cover.jpg");
        std::fs::write(&path, [7; 1000]).unwrap();
        let read = cover_bytes(&format!("file://{}", path.display())).await;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read, Some(vec![7; 1000]));
    }

    /// Whether a frame shows the cover at `url`, asked for if it is not here.
    fn shown(art: &mut Artwork, url: &str) -> bool {
        let mut shown = false;
        crate::shell::geometry::draw(16, 8, |frame, area, _| {
            shown = art.render_shaped(frame, area, url, Shape::Square);
        });
        shown
    }

    #[tokio::test]
    async fn a_cover_past_the_limit_is_not_drawn_and_one_within_it_is() {
        use crate::config::tests::{scan, TOO_LARGE};
        let mut drawn = Vec::new();
        for side in [8, TOO_LARGE] {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let mut art = Artwork::with_picker(Picker::halfblocks(), tx);
            let url = scan(side);
            assert!(!shown(&mut art, &url), "on its way");
            art.insert(rx.recv().await.expect("an answer"));
            drawn.push(shown(&mut art, &url));
        }
        assert_eq!(drawn, [true, false]);
    }

    #[tokio::test]
    async fn a_cover_whose_server_stops_midway_is_given_up_on() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/cover", server.local_addr().unwrap());
        // The listener's own server: no other of this machine is asked.
        music::picture::trust(&url);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Artwork::with_picker(Picker::halfblocks(), tx);
        assert!(!shown(&mut art, &url));
        let (mut client, _) = server.accept().await.unwrap();
        let _ = client.read(&mut [0; 4096]).await;
        // More than the connection holds, so sent only once it is being read.
        let half = vec![0; 16 * 1024 * 1024];
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            2 * half.len()
        );
        client.write_all(head.as_bytes()).await.unwrap();
        client.write_all(&half).await.unwrap();

        tokio::time::pause();
        let hour = std::time::Duration::from_secs(3600);
        let answer = tokio::time::timeout(hour, rx.recv()).await;
        let answer = answer.expect("given up on").expect("an answer");
        assert!(answer.decoded.is_none());
    }

    /// Draw a frame with each of these covers on a row of its own.
    fn page(
        term: &mut ratatui::Terminal<ratatui::backend::TestBackend>,
        art: &mut Artwork,
        covers: &[String],
    ) {
        term.draw(|frame| {
            for (y, url) in (0..).zip(covers) {
                art.render_shaped(frame, Rect::new(0, y, 2, 1), url, Shape::Square);
            }
        })
        .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn covers_past_those_loaded_at_once_are_asked_for_as_the_others_come() {
        use ratatui::{backend::TestBackend, Terminal};
        // All on one page, as the songs another member of a Session puts in
        // its queue are. None is there to be read, which is an answer too.
        let covers: Vec<_> = (0..AT_ONCE + 8)
            .map(|i| format!("file:///none/{i}.jpg"))
            .collect();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Artwork::with_picker(Picker::halfblocks(), tx);
        let mut term = Terminal::new(TestBackend::new(2, covers.len() as u16)).unwrap();
        let mut most = 0;
        for _ in &covers {
            page(&mut term, &mut art, &covers);
            let loading = |entry: &&Entry| matches!(entry, Entry::Loading { .. });
            most = most.max(art.cache.values().filter(loading).count());
            let minute = std::time::Duration::from_secs(60);
            let answer = tokio::time::timeout(minute, rx.recv()).await;
            art.insert(answer.expect("one was asked for").expect("an answer"));
        }
        assert_eq!(most, AT_ONCE);
        assert_eq!(art.cache.len(), covers.len(), "each was asked for");
    }

    #[tokio::test(start_paused = true)]
    async fn the_covers_of_a_page_that_was_left_make_room_for_those_of_the_next() {
        use ratatui::{backend::TestBackend, Terminal};
        // It takes the requests and answers none, as a server that hangs.
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        music::picture::trust(&format!("http://{address}"));
        let left: Vec<_> = (0..AT_ONCE)
            .map(|i| format!("http://{address}/{i}.jpg"))
            .collect();
        let next = ["file:///none/next.jpg".to_owned()];
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Artwork::with_picker(Picker::halfblocks(), tx);
        let mut term = Terminal::new(TestBackend::new(2, AT_ONCE as u16)).unwrap();
        let second = std::time::Duration::from_secs(1);
        page(&mut term, &mut art, &left);
        tokio::time::sleep(second).await;
        // Those of the frame before may still come further down in this one:
        // stopped as soon as one is drawn above them, they would start over.
        // Each holds a sender, beside the one kept here.
        page(&mut term, &mut art, &next);
        tokio::time::sleep(second).await;
        assert_eq!(art.tx.strong_count(), 1 + AT_ONCE, "none is stopped yet");
        for _ in 0..2 {
            page(&mut term, &mut art, &next);
        }
        let answer = tokio::time::timeout(second, rx.recv()).await;
        let answer = answer.expect("asked for at once").expect("an answer");
        assert_eq!(answer.url, next[0]);
        assert_eq!(art.tx.strong_count(), 1, "the others were stopped");
    }

    #[tokio::test(start_paused = true)]
    async fn a_cover_file_is_read_in_its_turn_and_not_held_while_it_waits() {
        let path = std::env::temp_dir().join(format!("sonora-tui-held-{}.png", std::process::id()));
        image::RgbImage::new(8, 8).save(&path).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Artwork::with_picker(Picker::halfblocks(), tx);
        let turns = DECODING.acquire_many(4).await;
        assert!(!shown(&mut art, &format!("file://{}", path.display())));
        let minute = std::time::Duration::from_secs(60);
        let early = tokio::time::timeout(minute, rx.recv()).await;
        assert!(early.is_err(), "answered with every turn taken");
        // Gone before its turn: nothing of it was read meanwhile.
        std::fs::remove_file(&path).unwrap();
        drop(turns);
        let answer = rx.recv().await.expect("an answer");
        assert!(answer.decoded.is_none());
    }

    #[tokio::test]
    async fn covers_still_on_their_way_take_no_turn_from_one_that_is_here() {
        // Takes each request and never answers it.
        let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let slow = format!("http://{}", server.local_addr().expect("its address"));
        music::picture::trust(&slow);
        let path = std::env::temp_dir().join(format!("sonora-tui-free-{}.png", std::process::id()));
        image::RgbImage::new(8, 8).save(&path).unwrap();
        let file = format!("file://{}", path.display());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Artwork::with_picker(Picker::halfblocks(), tx);
        // As many as there are turns.
        for n in 0..4 {
            assert!(!shown(&mut art, &format!("{slow}/{n}")));
        }
        assert!(!shown(&mut art, &file));
        let soon = std::time::Duration::from_secs(10);
        let answer = tokio::time::timeout(soon, rx.recv()).await;
        let _ = std::fs::remove_file(&path);
        let answer = answer.expect("decoded meanwhile").expect("an answer");
        assert_eq!(answer.url, file);
        assert!(answer.decoded.is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn a_cover_waits_for_its_turn_to_be_decoded() {
        let path = std::env::temp_dir().join(format!("sonora-tui-turn-{}.png", std::process::id()));
        image::RgbImage::new(8, 8).save(&path).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Artwork::with_picker(Picker::halfblocks(), tx);
        let turns = DECODING.acquire_many(4).await;
        assert!(!shown(&mut art, &format!("file://{}", path.display())));
        let minute = std::time::Duration::from_secs(60);
        let early = tokio::time::timeout(minute, rx.recv()).await;
        drop(turns);
        assert!(early.is_err(), "decoded with every turn taken");
        let answer = rx.recv().await.expect("an answer");
        let _ = std::fs::remove_file(&path);
        assert!(answer.decoded.is_some());
    }

    #[test]
    fn google_thumbnails_are_asked_for_at_card_size() {
        assert_eq!(
            sized("https://lh3.googleusercontent.com/abc=w60-h60-l90-rj"),
            "https://lh3.googleusercontent.com/abc=w544-h544-l90-rj"
        );
        assert_eq!(
            sized("https://lh3.googleusercontent.com/abc=w226-h226"),
            "https://lh3.googleusercontent.com/abc=w544-h544"
        );
        assert_eq!(
            sized("https://i.scdn.co/image/ab67616d00004851aabbcc"),
            "https://i.scdn.co/image/ab67616d0000b273aabbcc"
        );
        assert_eq!(
            sized("https://i.scdn.co/image/ab6761610000f178aabbcc"),
            "https://i.scdn.co/image/ab6761610000e5ebaabbcc"
        );
        assert_eq!(
            sized("https://i.scdn.co/image/ab67616d00001e02aabbcc"),
            "https://i.scdn.co/image/ab67616d0000b273aabbcc"
        );
        assert_eq!(
            sized("https://i.scdn.co/image/ab67616100005174aabbcc"),
            "https://i.scdn.co/image/ab6761610000e5ebaabbcc"
        );
        for untouched in [
            "https://i.scdn.co/image/ab67616d0000b273aabbcc",
            "https://i.scdn.co/image/short",
            "https://i.ytimg.com/vi/x/hqdefault.jpg",
            "https://resources.tidal.com/images/a/640x640.jpg?w=60-h",
            "https://lh3.googleusercontent.com/abc=w1200-h1200-l90-rj",
            "https://lh3.googleusercontent.com/abc=w60",
            "https://lh3.googleusercontent.com/abc=w60-h",
            "https://lh3.googleusercontent.com/abc",
        ] {
            assert_eq!(sized(untouched), untouched);
        }
    }

    #[test]
    fn a_cover_at_the_fold_is_cut_not_shrunk() {
        // The fold row drew miniatures: handing the widget the short area
        // scales the whole picture into it. What the web client shows is
        // the top of the cover at full size with the bottom cut off, so the
        // visible rows must match a whole row's, pixel for pixel.
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;

        let mut img = image::RgbImage::new(640, 640);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgb([(x / 3) as u8, (y / 3) as u8, 128]);
        }
        let image = image::DynamicImage::ImageRgb8(img);

        // Half blocks are the only protocol whose output lands in the
        // buffer where a test can read it back.
        let render = |rows: u16| {
            let mut art = Artwork::holding(Picker::halfblocks(), "u", image.clone());
            let mut term = Terminal::new(TestBackend::new(16, 8)).unwrap();
            term.draw(|f| {
                assert!(art.render_shaped(f, Rect::new(0, 0, 16, rows), "u", Shape::Square));
            })
            .unwrap();
            term.backend().buffer().clone()
        };

        let whole = render(8);
        let cut = render(5);

        // Within a shade: cutting resamples once more than drawing whole
        // does, so a channel can land a step either side. What must not
        // happen is the picture being scaled into the short area, which
        // moves these by tens.
        for y in 0..5 {
            for x in 0..16 {
                let (a, b) = (rgb(cut[(x, y)].fg), rgb(whole[(x, y)].fg));
                let off = a
                    .iter()
                    .zip(b.iter())
                    .map(|(p, q)| p.abs_diff(*q) as u32)
                    .max()
                    .unwrap_or(0);
                assert!(off <= 2, "row {y} column {x}: {a:?} against {b:?} whole");
            }
        }
    }

    #[test]
    fn a_cut_cover_encodes_no_larger_than_its_area() {
        // Why the cut is done on the pixels rather than by handing the
        // protocol a short area: iTerm2 and sixel draw nothing at all when
        // the encoding is larger than the area, so an encoding that
        // overhangs does not clip, the cover vanishes. This machine picked
        // iTerm2, and two attempts died on exactly that.
        let mut img = image::RgbImage::new(640, 640);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgb([(x / 3) as u8, (y / 3) as u8, 128]);
        }
        let image = image::DynamicImage::ImageRgb8(img);
        let picker = Picker::halfblocks();

        for rows in 1..8u16 {
            let mut ready = Ready::new(image.clone());
            let p = ready
                .cut(rows, 16, Size::new(16, 8), &picker)
                .expect("encodes");

            // Drawn into an area exactly that tall. iTerm2 and sixel bail
            // out and paint nothing when the encoding is bigger than the
            // area, so a cover that comes out blank here is one that would
            // have vanished on those terminals.
            use ratatui::backend::TestBackend;
            use ratatui::Terminal;
            let mut term = Terminal::new(TestBackend::new(16, 8)).unwrap();
            term.draw(|f| {
                f.render_widget(ratatui_image::Image::new(p), Rect::new(0, 0, 16, rows));
            })
            .unwrap();
            let buf = term.backend().buffer();
            let painted = (0..16)
                .flat_map(|x| (0..rows).map(move |y| (x, y)))
                .filter(|&(x, y)| buf[(x, y)].fg != ratatui::style::Color::Reset)
                .count();
            assert!(
                painted > 0,
                "a cover cut to {rows} rows painted nothing; its encoding overhangs the area"
            );
        }
    }

    /// A cell's colour as three channels, for comparing two renders.
    fn rgb(c: ratatui::style::Color) -> [u8; 3] {
        match c {
            ratatui::style::Color::Rgb(r, g, b) => [r, g, b],
            _ => [0, 0, 0],
        }
    }

    #[test]
    fn a_square_cover_is_as_tall_as_it_is_wide() {
        use ratatui_image::FontSize;
        // On a 19x30 cell, thirteen columns of cover are eight rows of it.
        // Getting this wrong is what decides a whole row is the fold one.
        assert_eq!(
            square_rows(
                13,
                FontSize {
                    width: 19,
                    height: 30
                }
            ),
            8
        );
        assert_eq!(
            square_rows(
                16,
                FontSize {
                    width: 10,
                    height: 20
                }
            ),
            8
        );
        assert_eq!(
            square_rows(
                1,
                FontSize {
                    width: 10,
                    height: 20
                }
            ),
            1
        );
        assert_eq!(
            square_rows(
                9,
                FontSize {
                    width: 8,
                    height: 0
                }
            ),
            9
        );
    }

    #[test]
    fn a_square_covers_width_is_never_taken_for_a_taller_one() {
        // What the layout gives a cover is read back as it is drawn: a row
        // more than it was given, and its bottom row is cut off.
        for (width, height) in [(14, 30), (7, 15), (19, 30), (8, 17), (9, 19), (10, 20)] {
            let cell = ratatui_image::FontSize { width, height };
            for rows in 1..=60 {
                let cols = square_cols(rows, cell);
                let read = square_rows(cols, cell);
                assert_eq!(read, rows, "{cols} columns of {width}x{height}");
            }
        }
    }

    #[test]
    fn a_tall_cover_on_a_narrow_cell_keeps_its_bottom_row() {
        let cell = ratatui_image::FontSize {
            width: 14,
            height: 30,
        };
        // The one way to say how large a cell is without a terminal to ask.
        #[allow(deprecated)]
        let mut picker = Picker::from_fontsize(cell);
        picker.set_protocol_type(ratatui_image::picker::ProtocolType::Halfblocks);
        // Red, but for a blue strip along its bottom: half a row of it at
        // twenty-one rows.
        let picture = image::RgbImage::from_fn(640, 640, |_, y| match y < 620 {
            true => image::Rgb([255, 0, 0]),
            false => image::Rgb([0, 0, 255]),
        });
        let mut art = Artwork::holding(picker, "u", image::DynamicImage::ImageRgb8(picture));
        let rows = 21;
        let area = Rect::new(0, 0, square_cols(rows, cell), rows);
        let buf = crate::shell::geometry::draw(60, rows, |f, _, _| {
            assert!(art.render_shaped(f, area, "u", Shape::Square));
        });
        let last = &buf[(20, rows - 1)];
        let blue = |c| matches!(rgb(c), [red, _, blue] if blue > red);
        assert!(blue(last.fg) || blue(last.bg), "{last:?}");
    }

    /// A file for a cover to be read from, not there yet, and its address.
    fn on_disk(name: &str) -> (std::path::PathBuf, String) {
        let file = format!("sonora-tui-{name}-{}.png", std::process::id());
        let file = std::env::temp_dir().join(file);
        let url = format!("file://{}", file.display());
        (file, url)
    }

    /// How many covers are on their way: each holds a sender, beside the one
    /// kept here.
    fn on_their_way(art: &Artwork) -> usize {
        art.tx.strong_count() - 1
    }

    #[tokio::test(start_paused = true)]
    async fn a_cover_that_failed_is_asked_for_again_less_and_less_often() {
        // The network was down for a moment, and the cover stayed blank for
        // as long as the app ran. Asked for again by every frame instead,
        // one that is nowhere would be thirty requests a second.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Artwork::with_picker(Picker::halfblocks(), tx);
        let (file, url) = on_disk("failed");

        let start = Instant::now();
        let mut asked = Vec::new();
        // A frame every ten seconds, and one right after each answer.
        for _ in 0..115 {
            assert!(!shown(&mut art, &url));
            if on_their_way(&art) == 0 {
                tokio::time::advance(Duration::from_secs(10)).await;
                continue;
            }
            asked.push(start.elapsed().as_secs());
            art.insert(rx.recv().await.expect("an answer"));
        }
        assert_eq!(asked, [0, 30, 90, 210, 450, 750, 1050]);

        image::RgbImage::new(8, 8).save(&file).unwrap();
        tokio::time::advance(RETRY_AFTER * 10).await;
        assert!(!shown(&mut art, &url));
        assert_eq!(on_their_way(&art), 1);
        let found = rx.recv().await.expect("an answer");
        let _ = std::fs::remove_file(&file);
        art.insert(found);
        assert!(shown(&mut art, &url));
    }

    #[test]
    fn half_blocks_actually_draw_the_picture() {
        // The failure this came from: with no protocol, every cover became
        // one flat grey rectangle. A fallback that paints a solid block is
        // not a fallback. This draws a real gradient and checks the cells
        // differ from each other.
        let mut img = image::RgbImage::new(64, 64);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgb([(x * 4) as u8, (y * 4) as u8, 128]);
        }
        let image = image::DynamicImage::ImageRgb8(img);

        let mut art = Artwork::holding(Picker::halfblocks(), "u", image);
        let buf = crate::shell::geometry::draw(16, 8, |f, area, _| {
            assert!(art.render_shaped(f, area, "u", Shape::Square));
        });
        let colours: std::collections::HashSet<_> = (0..8)
            .flat_map(|y| (0..16).map(move |x| (x, y)))
            .map(|(x, y)| format!("{:?}/{:?}", buf[(x, y)].fg, buf[(x, y)].bg))
            .collect();
        assert!(
            colours.len() > 8,
            "a gradient must produce many distinct cells, got {}",
            colours.len()
        );
    }

    #[test]
    fn rounding_clears_the_corners_and_keeps_the_middle() {
        // A square photo in a row of circles is the thing people notice
        // first, and masking cannot happen after the fact: the image
        // protocols write pixels straight to the terminal.
        use image::GenericImageView as _;

        let mut img = image::RgbaImage::new(64, 64);
        for px in img.pixels_mut() {
            *px = image::Rgba([200, 100, 50, 255]);
        }
        let out = round_off(image::DynamicImage::ImageRgba8(img));

        assert_eq!(
            out.get_pixel(0, 0).0[3],
            0,
            "the top-left corner must be cut away"
        );
        assert_eq!(out.get_pixel(63, 0).0[3], 0, "and the top-right");
        assert_eq!(out.get_pixel(0, 63).0[3], 0);
        assert_eq!(out.get_pixel(63, 63).0[3], 0);

        assert_eq!(
            out.get_pixel(32, 32).0[3],
            255,
            "the middle must be untouched"
        );
        assert_eq!(
            out.get_pixel(32, 2).0[3],
            255,
            "and so must the top edge's centre"
        );
        assert_eq!(out.get_pixel(2, 32).0[3], 255);

        // The colour must survive; only the alpha changes.
        assert_eq!(&out.get_pixel(32, 32).0[..3], &[200, 100, 50]);
    }

    #[test]
    fn the_transparency_survives_encoding() {
        // Masking is pointless if the pipeline flattens alpha: the corners
        // would come back as black squares, which is worse than leaving the
        // photo square. iTerm2 and kitty carry PNG, which keeps it.
        use image::GenericImageView as _;

        let mut img = image::RgbaImage::new(64, 64);
        for px in img.pixels_mut() {
            *px = image::Rgba([200, 100, 50, 255]);
        }
        let rounded = round_off(image::DynamicImage::ImageRgba8(img));

        let mut png: Vec<u8> = Vec::new();
        rounded
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("encode");
        let back = image::load_from_memory(&png).expect("decode");

        assert_eq!(
            back.get_pixel(0, 0).0[3],
            0,
            "the corner must still be transparent"
        );
        assert_eq!(back.get_pixel(32, 32).0[3], 255);
    }

    #[test]
    fn rounding_a_degenerate_image_does_not_panic() {
        for (w, h) in [(0u32, 0u32), (1, 1), (1, 64), (64, 1), (3, 2)] {
            let img = image::RgbaImage::new(w, h);
            let _ = round_off(image::DynamicImage::ImageRgba8(img));
        }
    }

    #[test]
    fn a_cover_gives_way_to_a_message_only_where_the_terminal_cannot_draw_both() {
        use ratatui_image::picker::ProtocolType::{Halfblocks, Iterm2, Kitty, Sixel};
        let cover = Rect::new(4, 0, 16, 8);
        let (over_its_end, over_it_all) = (Rect::new(12, 0, 28, 1), Rect::new(0, 0, 40, 1));
        let drawn = |protocol, covered| {
            let mut picker = Picker::halfblocks();
            picker.set_protocol_type(protocol);
            let image = image::DynamicImage::ImageRgb8(image::RgbImage::new(64, 64));
            let mut art = Artwork::holding(picker, "u", image);
            art.covered = covered;
            let mut drawn = false;
            crate::shell::geometry::draw(40, 8, |f, _, _| {
                drawn = art.render_shaped(f, cover, "u", Shape::Square);
            });
            drawn
        };
        for (protocol, both) in [
            (Halfblocks, [true, true]),
            (Kitty, [true, false]),
            (Iterm2, [false, false]),
            (Sixel, [false, false]),
        ] {
            let drawn = [over_its_end, over_it_all].map(|message| drawn(protocol, message));
            assert_eq!(drawn, both, "{protocol:?}");
        }
    }

    #[test]
    fn a_cover_gives_way_to_a_box_only_where_the_terminal_cannot_draw_both() {
        use ratatui_image::picker::ProtocolType::{Halfblocks, Iterm2, Kitty, Sixel};
        let cover = Rect::new(4, 0, 16, 8);
        // Over its right side, in the middle of it, over its left under the
        // first row, and over the whole of its left.
        let boxes = [(12, 0, 28, 8), (8, 2, 6, 4), (0, 1, 12, 7), (0, 0, 12, 8)];
        let boxes = boxes.map(|(x, y, width, height)| Rect::new(x, y, width, height));
        for (protocol, new, on_screen) in [
            (Halfblocks, [true; 4], [true; 4]),
            (
                Kitty,
                [true, false, false, false],
                [true, false, false, false],
            ),
            (Iterm2, [false; 4], [true, true, true, false]),
            (Sixel, [false; 4], [true, true, true, false]),
        ] {
            let mut picker = Picker::halfblocks();
            picker.set_protocol_type(protocol);
            // Whether each frame draws the cover, given the box over it.
            let drawn = |frames: &[Rect]| -> Vec<bool> {
                let image = image::DynamicImage::ImageRgb8(image::RgbImage::new(64, 64));
                let mut art = Artwork::holding(picker.clone(), "u", image);
                let frame = |over: &Rect| {
                    art.next_frame();
                    art.taken = over.positions().collect();
                    let mut drawn = false;
                    crate::shell::geometry::draw(40, 8, |f, _, _| {
                        drawn = art.render_shaped(f, cover, "u", Shape::Square);
                    });
                    drawn
                };
                frames.iter().map(frame).collect()
            };
            for (i, over) in boxes.into_iter().enumerate() {
                assert_eq!(drawn(&[over]), [new[i]], "new, {protocol:?}, {over}");
                let after = drawn(&[Rect::ZERO, over, over]);
                assert_eq!(after[1..], [on_screen[i]; 2], "{protocol:?}, {over}");
            }
        }
    }

    #[test]
    fn half_blocks_leave_the_corners_of_a_round_cover_empty() {
        // Half blocks carry no alpha, so the corners `round_off` cleared
        // came out black: a face in a black square, in a row of circles.
        use ratatui::backend::TestBackend;
        use ratatui::style::Color;
        use ratatui::Terminal;

        let red = image::RgbaImage::from_pixel(320, 320, image::Rgba([255, 0, 0, 255]));
        let picker = Picker::halfblocks();
        let draw = |shape: Shape, rows: u16| {
            // Both shapes from the square picture: that is what the
            // half-block decode keeps, the circle being cut afterwards.
            let image = image::DynamicImage::ImageRgba8(red.clone());
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            let mut art = Artwork::with_picker(picker.clone(), tx);
            art.cache
                .insert(("u".into(), shape), Entry::Ready(Ready::new(image)));
            let mut term = Terminal::new(TestBackend::new(16, 8)).unwrap();
            term.draw(|f| {
                // A selection band under the card, as a selected card has.
                f.render_widget(
                    ratatui::widgets::Block::default()
                        .style(ratatui::style::Style::default().bg(Color::Blue)),
                    f.area(),
                );
                assert!(art.render_shaped(f, Rect::new(0, 0, 16, rows), "u", shape));
            })
            .unwrap();
            term.backend().buffer().clone()
        };

        let round = draw(Shape::Round, 8);
        let corner = &round[(0, 0)];
        assert_eq!(corner.symbol(), " ", "the corner is empty, not black");
        assert_eq!(
            corner.bg,
            Color::Blue,
            "and shows the band that was under the card"
        );
        let centre = &round[(8, 4)];
        assert_eq!(centre.bg, Color::Rgb(255, 0, 0), "the face is still there");
        // The stencil is geometry: the four corners come out the same, and
        // the edge keeps the picture's own colour rather than a blend.
        let empty =
            |x: u16, y: u16| round[(x, y)].symbol() == " " && round[(x, y)].bg == Color::Blue;
        assert!(empty(15, 0) && empty(0, 7) && empty(15, 7));
        let edge = &round[(3, 0)];
        assert!(
            edge.fg == Color::Rgb(255, 0, 0) || edge.bg == Color::Rgb(255, 0, 0),
            "an edge cell holds pure red, not red mixed with black: {edge:?}"
        );

        // Cut at the fold, a cover shows the top of that same circle, not
        // another one squashed into the rows that are left.
        let cut = draw(Shape::Round, 5);
        for (x, y) in (0..5).flat_map(|y| (0..16).map(move |x| (x, y))) {
            assert_eq!(cut[(x, y)], round[(x, y)], "row {y} column {x}");
        }

        let square = draw(Shape::Square, 8);
        assert_eq!(
            square[(0, 0)].bg,
            Color::Rgb(255, 0, 0),
            "a square cover keeps its corners"
        );
    }

    #[test]
    fn one_cover_drawn_at_two_sizes_keeps_both() {
        // An artist page draws an album's cover on its card and again,
        // smaller, beside each top track from it. Kitty draws a placement
        // with whatever image was last sent under its id, so when the two
        // shared one encoding, each frame re-sent it at one size and then
        // the other: the tracks showed a corner of the card's picture, or
        // the card a stamp of the tracks'.
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;

        let mut picker = Picker::halfblocks();
        picker.set_protocol_type(ratatui_image::picker::ProtocolType::Kitty);
        let image = image::DynamicImage::ImageRgb8(image::RgbImage::new(640, 640));
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Artwork::with_picker(picker, tx);
        art.cache
            .insert(("u".into(), Shape::Square), Entry::Ready(Ready::new(image)));
        let (track, card) = (Rect::new(0, 0, 4, 2), Rect::new(0, 2, 16, 8));
        let mut term = Terminal::new(TestBackend::new(16, 10)).unwrap();
        let mut frame = || {
            term.draw(|f| {
                assert!(art.render_shaped(f, track, "u", Shape::Square));
                assert!(art.render_shaped(f, card, "u", Shape::Square));
            })
            .unwrap();
            let buf = term.backend().buffer();
            let first = |a: Rect| buf[(a.x, a.y)].clone();
            (first(track), first(card))
        };

        let (track_cell, card_cell) = frame();
        assert_ne!(
            track_cell.fg, card_cell.fg,
            "each size is placed from an image of its own"
        );
        let (track_cell, card_cell) = frame();
        for (what, cell) in [("track", track_cell), ("card", card_cell)] {
            assert!(
                !cell.symbol().contains("\x1b_G"),
                "the {what}'s image is not sent again on the next frame"
            );
        }
    }

    /// A terminal that draws pictures, not half blocks.
    fn kitty() -> Picker {
        let mut picker = Picker::halfblocks();
        picker.set_protocol_type(ratatui_image::picker::ProtocolType::Kitty);
        picker
    }

    fn held(art: &Artwork, url: &str) -> bool {
        art.cache.contains_key(&(url.to_owned(), Shape::Square))
    }

    #[test]
    fn the_larger_pictures_of_a_cover_are_let_go_of_at_the_next_one_even_those_still_coming() {
        // The largest pictures of all, which only Zen draws: kept, they would
        // take the place of the covers of the page behind it, a song after
        // another.
        let mut art = Artwork::holding(kitty(), "small", image::DynamicImage::new_rgb8(8, 8));
        assert!(art.start_larger("small"));
        assert!(!art.start_larger("small"), "looked up once");
        art.larger_found("small", vec!["original".into(), "large".into()]);
        art.hold("large", image::DynamicImage::new_rgb8(8, 8));
        art.cache.insert(
            ("original".into(), Shape::Square),
            Entry::Loading {
                _task: tokio::task::JoinSet::new(),
                drawn: 0,
                wait: RETRY_AFTER,
            },
        );

        assert!(art.start_larger("next"));
        assert!(!held(&art, "large") && !held(&art, "original"));
        assert!(held(&art, "small"), "the rows still show this one");
        art.insert(Loaded {
            url: "original".into(),
            shape: Shape::Square,
            decoded: Some(Ready::new(image::DynamicImage::new_rgb8(8, 8))),
        });
        assert!(!held(&art, "original"), "it came too late to be drawn");

        // An answer about the song before is not this one's.
        art.larger_found("small", vec!["large".into()]);
        assert_eq!(art.larger, Some(("next".into(), Vec::new())));
    }

    /// The cover at `url`, asked for by now, comes: seven megabytes, as one
    /// of a file can be.
    fn comes(art: &mut Artwork, url: &str) {
        art.insert(Loaded {
            url: url.to_owned(),
            shape: Shape::Square,
            decoded: Some(Ready::new(image::DynamicImage::new_rgb8(1500, 1500))),
        });
    }

    #[tokio::test]
    async fn the_covers_drawn_longest_ago_are_let_go_of_and_asked_for_again() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(2, 1)).unwrap();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Artwork::with_picker(kitty(), tx);
        let covers: Vec<_> = (0..60).map(|i| format!("file:///none/{i}")).collect();
        let late = ["file:///none/late".to_owned()];
        page(&mut term, &mut art, &late);
        for (i, cover) in covers.iter().enumerate() {
            page(&mut term, &mut art, &covers[i..=i]);
            comes(&mut art, cover);
            // Drawn all along, as the cover in the bar is.
            page(&mut term, &mut art, &covers[..1]);
        }
        // Its row was scrolled past before the others were on screen.
        comes(&mut art, &late[0]);

        let kept: Vec<usize> = (0..60).filter(|i| held(&art, &covers[*i])).collect();
        let room = HELD_BYTES / (1500 * 1500 * 3);
        assert_eq!(kept.len(), room);
        assert_eq!(kept[0], 0, "the first to come, and still drawn");
        assert_eq!(kept[1..], Vec::from_iter(61 - room..60));
        assert!(!held(&art, &late[0]));

        page(&mut term, &mut art, &covers[1..=1]);
        assert!(held(&art, &covers[1]), "asked for again");
    }

    #[tokio::test]
    async fn covers_on_screen_are_kept_whatever_they_take_even_under_a_message() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(2, 60)).unwrap();
        let mut picker = Picker::halfblocks();
        picker.set_protocol_type(ratatui_image::picker::ProtocolType::Iterm2);
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Artwork::with_picker(picker, tx);
        // Over all of them: none is drawn until it goes.
        art.covered = Rect::new(0, 0, 2, 60);
        let covers: Vec<_> = (0..60).map(|i| format!("file:///none/{i}")).collect();
        for cover in &covers {
            page(&mut term, &mut art, &covers);
            comes(&mut art, cover);
        }
        assert!(art.held() > HELD_BYTES);
        assert!(covers.iter().all(|cover| held(&art, cover)));
    }

    #[test]
    fn what_a_cover_takes_counts_what_is_sent_of_it() {
        // Kitty is sent as much of a 320 pixel cover for one card as the
        // picture takes.
        let mut art = Artwork::holding(kitty(), "u", image::DynamicImage::new_rgb8(320, 320));
        let picture = 320 * 320 * 3;
        assert_eq!(art.held(), picture);

        let (whole, cut) = (Rect::new(0, 0, 16, 8), Rect::new(16, 0, 16, 5));
        let buf = crate::shell::geometry::draw(32, 8, |f, _, _| {
            for area in [whole, cut] {
                assert!(art.render_shaped(f, area, "u", Shape::Square));
            }
        });
        let sent = |area: Rect| buf[area.as_position()].symbol().len();
        let sent = sent(whole) + sent(cut);
        let counted = art.held() - picture;
        assert!(counted.abs_diff(sent) < sent / 100, "{counted} for {sent}");
    }

    #[test]
    fn half_blocks_are_never_given_a_larger_picture() {
        let picker = Picker::halfblocks();
        let mut art = Artwork::holding(picker, "small", image::DynamicImage::new_rgb8(8, 8));
        assert!(!art.start_larger("small"));
    }

    #[test]
    fn a_cover_keeps_the_encodings_of_its_latest_sizes_only() {
        // A terminal resized a step at a time asks for a new size each
        // step; the encodings of the old ones must not pile up.
        let picker = Picker::halfblocks();
        let mut ready = Ready::new(image::DynamicImage::ImageRgb8(image::RgbImage::new(8, 8)));
        let sizes: Vec<Size> = (1..=6).map(|w| Size::new(w, 3)).collect();
        for size in &sizes {
            ready.whole(*size, &picker);
        }
        let kept: Vec<Size> = ready.whole.iter().map(|(size, _)| *size).collect();
        assert_eq!(kept, sizes[2..]);
    }

    #[tokio::test]
    async fn a_cover_comes_encoded_whole_and_as_its_page_cuts_it_at_the_fold() {
        let (file, url) = on_disk("fold");
        image::RgbImage::new(64, 64).save(&file).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Artwork::with_picker(kitty(), tx);
        let draws = |art: &mut Artwork, area| {
            let mut drawn = false;
            crate::shell::geometry::draw(16, 8, |f, _, _| {
                drawn = art.render_shaped(f, area, &url, Shape::Square);
            });
            drawn
        };
        let encoded = |art: &Artwork| match art.cache.values().next() {
            Some(Entry::Ready(ready)) => {
                let whole: Vec<Size> = ready.whole.iter().map(|(size, _)| *size).collect();
                (whole, ready.cut.as_ref().map(|(size, _)| *size))
            }
            _ => panic!("not decoded"),
        };

        let mut came = Vec::new();
        for (cols, rows) in [(16, 5), (9, 8), (10, 3), (16, 8), (4, 2)] {
            let area = Rect::new(0, 0, cols, rows);
            art.cache.clear();
            assert!(!draws(&mut art, area));
            art.insert(rx.recv().await.unwrap());
            came.push(encoded(&art));
            assert!(draws(&mut art, area));
            assert_eq!(came.last(), Some(&encoded(&art)), "drawn from what came");
        }
        let _ = std::fs::remove_file(&file);

        let (card, track) = (vec![Size::new(16, 8)], vec![Size::new(4, 2)]);
        let at_the_fold = Some(Size::new(16, 5));
        let expected = [
            (card.clone(), at_the_fold),
            // The last of a shelf.
            (card.clone(), Some(Size::new(9, 8))),
            // The last of one at the fold, taken for a smaller cover.
            (vec![Size::new(10, 5)], Some(Size::new(10, 3))),
            // Drawn whole, and scrolling may take it to the fold.
            (card, at_the_fold),
            // Of a size the page cuts nowhere.
            (track, None),
        ];
        assert_eq!(came, expected);
    }

    #[test]
    fn the_same_cover_can_be_held_both_square_and_round() {
        // An album cover stands in for a missing artist portrait, so one URL
        // is wanted both ways. A cache keyed by URL alone would let whichever
        // view asked first decide how it looked everywhere.
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Artwork::with_picker(Picker::halfblocks(), tx);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let card = Size::new(16, 8);
        rt.block_on(async {
            art.request_shaped("https://example.invalid/a.jpg", Shape::Square, card, None);
            art.request_shaped("https://example.invalid/a.jpg", Shape::Round, card, None);
        });
        assert_eq!(art.cache.len(), 2, "one URL, two shapes, two entries");
    }

    #[tokio::test]
    async fn a_cover_is_requested_once_and_then_awaited() {
        // Before the fallback existed, a missing protocol marked every URL
        // Failed without fetching. Now the request goes out, and the frames
        // drawn until its answer send no other.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut art = Artwork::with_picker(Picker::halfblocks(), tx);
        for _ in 0..3 {
            assert!(!shown(&mut art, "file:///no/such/cover.png"));
        }
        assert_eq!(on_their_way(&art), 1);
        assert!(rx.recv().await.is_some());
    }
}

#[cfg(test)]
mod cut_alignment {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::layout::Rect;
    use ratatui::Terminal;

    /// The columns a cover paints in the top row, `R` for its red left half
    /// and `B` for its blue right half, drawn `rows` deep into `w` columns.
    fn painted(w: u16, rows: u16) -> String {
        let mut img = image::RgbImage::new(640, 640);
        for (x, _y, px) in img.enumerate_pixels_mut() {
            *px = if x < 320 {
                image::Rgb([255, 0, 0])
            } else {
                image::Rgb([0, 0, 255])
            };
        }
        let image = image::DynamicImage::ImageRgb8(img);
        let mut art = Artwork::holding(Picker::halfblocks(), "u", image);
        let mut term = Terminal::new(TestBackend::new(w, 3)).unwrap();
        term.draw(|f| {
            art.render_shaped(f, Rect::new(0, 0, w, rows), "u", Shape::Square);
        })
        .unwrap();
        let buf = term.backend().buffer();
        (0..w)
            .map(|x| match buf[(x, 0)].fg {
                ratatui::style::Color::Rgb(r, _, b) if r > b => 'R',
                ratatui::style::Color::Rgb(..) => 'B',
                _ => '.',
            })
            .collect()
    }

    #[test]
    fn a_cut_cover_paints_the_same_columns_as_the_whole_one() {
        // A square cover in a column wider than it is tall fills only as
        // many columns as its height allows, and the whole and the cut have
        // to agree on which: stretched to the full width, the cut row's
        // artwork sat a column to the right of the rows above it.
        for w in [6u16, 7, 8, 9] {
            assert_eq!(painted(w, 1), painted(w, 3), "at {w} columns");
        }
    }
}
