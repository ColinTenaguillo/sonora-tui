//! The left navigation column, following the web client's structure:
//! three top entries, a Collection group, then the user's playlists with
//! their item counts.

use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::keymap::Keymap;
use super::theme::Palette;

// The nav entries are the domain's. The label and icon each is drawn with
// are this module's.
pub use crate::domain::Section;

impl Section {
    pub fn label(&self) -> &'static str {
        match self {
            Section::Music => "Music",
            Section::Explore => "Explore",
            Section::Picks => "Editors' picks",
            Section::Playlists => "Playlists",
            Section::Albums => "Albums",
            Section::Tracks => "Tracks",
            Section::Profiles => "Profiles",
            Section::Radio => "Radio",
            Section::Releases => "New releases",
            Section::Settings => "Settings",
        }
    }

    /// The icon beside the name, from whichever set is in use.
    pub fn icon(&self) -> &'static str {
        use super::icons;
        match self {
            Section::Music => icons::music(),
            Section::Explore => icons::explore(),
            Section::Picks => icons::picks(),
            Section::Playlists => icons::playlists(),
            Section::Albums => icons::albums(),
            Section::Tracks => icons::tracks(),
            Section::Profiles => icons::profiles(),
            Section::Radio => icons::radio(),
            Section::Releases => icons::releases(),
            Section::Settings => icons::settings(),
        }
    }

    /// Listed only where the service signed in to offers it.
    fn offered_alone(&self) -> bool {
        matches!(self, Section::Radio | Section::Releases | Section::Picks)
    }

    /// True for the entries under the "Collection" heading.
    ///
    /// Settings sits below the collection rather than in it: it is not a
    /// shelf of the user's music, it is where the app is configured.
    fn in_collection(&self) -> bool {
        !matches!(
            self,
            Section::Music | Section::Explore | Section::Picks | Section::Settings
        )
    }
}

#[derive(Debug, Default)]
pub struct SidebarState {
    index: usize,
    /// The entries listed only where the service offers them that it
    /// does: Radio where it keeps stations, New releases where it lists
    /// them.
    offered: Vec<Section>,
}

impl SidebarState {
    /// The entries listed, in order: the number beside each, and the key
    /// that reaches it, is its place here.
    pub fn shown(&self) -> Vec<Section> {
        let listed = |s: &Section| !s.offered_alone() || self.offered.contains(s);
        Section::ALL.into_iter().filter(listed).collect()
    }

    /// The entry selected: `step` and `select` keep the index within
    /// those listed, and `set_offered` moves it off an entry that goes.
    pub fn section(&self) -> Section {
        self.shown()[self.index]
    }

    /// Clamps rather than wrapping: running off the end of a nav list and
    /// reappearing at the top is disorienting.
    pub fn next(&mut self) {
        self.step(true);
    }

    pub fn previous(&mut self) {
        self.step(false);
    }

    fn step(&mut self, down: bool) {
        let listed = self.shown().len();
        super::cursor::step(&mut self.index, down, 1, listed);
    }

    /// Jump straight to a section, as opening a playlist does.
    pub fn select(&mut self, section: Section) {
        if let Some(i) = self.shown().iter().position(|s| *s == section) {
            self.index = i;
        }
    }

    /// The entries the service signed in to offers listed, the others
    /// not, with the entry selected kept; that one gone, the one after it.
    pub fn set_offered(&mut self, offered: &[Section]) {
        let at = self.section();
        self.offered = offered.to_vec();
        let shown = self.shown();
        let from = Section::ALL.into_iter().skip_while(|s| *s != at);
        // Settings, listed everywhere, is last: there is always one after.
        let mut kept = from.filter_map(|s| shown.iter().position(|listed| *listed == s));
        self.index = kept.next().unwrap_or_default();
    }
}

pub fn render(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    state: &SidebarState,
    focused: bool,
    keymap: &Keymap,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let mut lines: Vec<Line> = Vec::new();
    let selected = state.section();

    let mut collection_heading_drawn = false;
    for (at, section) in state.shown().into_iter().enumerate() {
        // The "Collection" heading goes above the first entry that belongs to
        // it, so adding a section later does not need this to be re-counted.
        if section.in_collection() && !collection_heading_drawn {
            lines.push(Line::from(""));
            lines.push(Line::styled("  Collection", palette.section_heading()));
            collection_heading_drawn = true;
        }

        let style = if section == selected && focused {
            palette.nav_selected()
        } else if section == selected {
            palette.row_unfocused()
        } else {
            palette.nav_idle()
        };
        // Padded to the pane's width so the selected row's background runs
        // the whole way across. A styled line only paints the cells its
        // text occupies, which left the highlight stopping mid-row.
        //
        // The number that reaches this entry is written at the end of it:
        // the key is no use to anyone who cannot see which is which.
        let number = keymap.named(&(at + 1).to_string());
        let row = Rect {
            y: area.y + lines.len() as u16,
            height: 1,
            ..area
        };
        let go = super::mouse::Spot::Does(super::Action::GoToSection(section));
        // Past the pane's bottom, where it is not drawn, it is no cell.
        super::mouse::mark(row.intersection(area), go);
        lines.push(Line::styled(
            format!(
                "  {} {:width$}{number} ",
                section.icon(),
                section.label(),
                width = (area.width as usize).saturating_sub(6),
            ),
            style,
        ));
    }

    frame.render_widget(Paragraph::new(lines), area);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_selected_entry_is_shaded_across_the_whole_pane() {
        // A styled line paints only the cells its text occupies, so the
        // highlight stopped where the label did.
        let state = SidebarState::default();
        let buf = crate::shell::geometry::draw(26, 14, move |f, area, p| {
            render(f, area, p, &state, true, &Keymap::default());
        });

        let row = crate::shell::geometry::find(&buf, "Music").expect("the entry");
        let shaded = (0..26)
            .filter(|x| buf[(*x, row.row)].bg != ratatui::style::Color::Reset)
            .count();
        assert_eq!(
            shaded,
            26,
            "every column of the row is shaded, found {shaded}\n{}",
            crate::shell::geometry::text(&buf)
        );
    }

    #[test]
    fn an_unselected_entry_is_not_shaded() {
        let state = SidebarState::default();
        let buf = crate::shell::geometry::draw(26, 14, move |f, area, p| {
            render(f, area, p, &state, true, &Keymap::default());
        });
        let row = crate::shell::geometry::find(&buf, "Explore").expect("the entry");
        let shaded = (0..26)
            .filter(|x| buf[(*x, row.row)].bg != ratatui::style::Color::Reset)
            .count();
        assert_eq!(shaded, 0, "only the selected row is shaded");
    }

    #[test]
    fn every_section_has_a_label_and_an_icon() {
        for s in Section::ALL {
            assert!(!s.label().is_empty());
            assert!(!s.icon().is_empty());
        }
    }

    #[test]
    fn the_collection_group_starts_at_playlists() {
        // The heading is drawn before the first collection entry, so the split
        // must land where the web client puts it.
        assert!(!Section::Music.in_collection());
        assert!(!Section::Explore.in_collection());
        assert!(Section::Playlists.in_collection());
        assert!(Section::Profiles.in_collection());
    }

    #[test]
    fn radio_is_listed_only_on_a_service_that_keeps_stations_and_the_numbers_follow() {
        let mut s = SidebarState::default();
        assert!(!s.shown().contains(&Section::Radio));
        assert_eq!(s.shown().len(), 7);
        s.select(Section::Radio);
        assert_eq!(s.section(), Section::Music, "nowhere to go");
        s.select(Section::Settings);
        s.set_offered(&[Section::Radio]);
        assert_eq!(s.section(), Section::Settings, "still there");
        assert_eq!(
            &s.shown()[5..],
            [Section::Profiles, Section::Radio, Section::Settings]
        );
        let buf = crate::shell::geometry::draw(26, 16, |f, area, p| {
            render(f, area, p, &s, true, &Keymap::default());
        });
        let text = crate::shell::geometry::text(&buf);
        let line = |name: &str| text.lines().find(|l| l.contains(name)).map(str::trim_end);
        assert!(line("Radio").is_some_and(|l| l.ends_with('7')), "{text}");
        assert!(line("Settings").is_some_and(|l| l.ends_with('8')), "{text}");
        s.select(Section::Radio);
        s.set_offered(&[]);
        assert_eq!(s.section(), Section::Settings, "the one after it");
    }

    #[test]
    fn the_readme_gives_the_number_settings_has_on_each_service() {
        let readme = include_str!("../../README.md").replace("\r\n", "\n");
        let paragraph = |holding: &str| {
            let mut all = readme.split("\n\n").map(|p| p.replace('\n', " "));
            all.find(|p| p.contains(holding)).unwrap_or_default()
        };
        let settings = paragraph("Settings (`7`");
        // What a service adds is sonora's to say, once signed in to it.
        for (service, adds) in [
            ("YouTube Music", &[Section::Releases][..]),
            ("Subsonic", &[Section::Radio]),
            ("Spotify", &[Section::Releases, Section::Picks]),
        ] {
            let mut s = SidebarState::default();
            s.set_offered(adds);
            let before = settings.split(service).next().unwrap_or_default();
            let said = before.rsplit('`').nth(1).unwrap_or_default();
            assert_eq!(said, s.shown().len().to_string(), "{service}: {settings}");
        }
        let releases = paragraph("a nav entry New releases");
        assert!(releases.contains("YouTube Music"), "{releases}");
    }

    #[test]
    fn an_entry_that_goes_leaves_the_one_after_it_selected_whatever_else_goes() {
        let mut s = SidebarState::default();
        s.set_offered(&[Section::Picks, Section::Releases]);
        s.select(Section::Releases);
        // Signed in to a service with neither: two fewer entries, the
        // place of New releases is past the end of the list.
        s.set_offered(&[]);
        assert_eq!(s.section(), Section::Settings);
        s.set_offered(&[Section::Picks]);
        s.select(Section::Picks);
        s.set_offered(&[]);
        assert_eq!(s.section(), Section::Playlists);
    }

    #[test]
    fn navigation_clamps_at_both_ends() {
        let mut s = SidebarState::default();
        assert_eq!(s.section(), Section::Music);

        for _ in 0..50 {
            s.next();
        }
        assert_eq!(
            s.section(),
            *Section::ALL.last().expect("the nav is not empty"),
            "must stop at the last entry"
        );

        for _ in 0..50 {
            s.previous();
        }
        assert_eq!(s.section(), Section::Music, "must stop at the first entry");
    }

    #[test]
    fn renders_in_a_pane_too_short_for_the_nav_without_panicking() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;

        let palette = Palette::detect();
        let state = SidebarState::default();

        // Fewer rows than there are entries.
        let mut terminal = Terminal::new(TestBackend::new(26, 4)).unwrap();
        terminal
            .draw(|f| render(f, f.area(), &palette, &state, true, &Keymap::default()))
            .unwrap();
    }

    #[test]
    fn renders_in_a_one_cell_pane_without_panicking() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;

        let palette = Palette::detect();
        let state = SidebarState::default();
        let mut terminal = Terminal::new(TestBackend::new(1, 1)).unwrap();
        terminal
            .draw(|f| render(f, f.area(), &palette, &state, false, &Keymap::default()))
            .unwrap();
    }
}
