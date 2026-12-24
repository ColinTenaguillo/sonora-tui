use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

use super::layout::centred;
use crate::config::Server;

#[derive(Debug, Clone, Default)]
pub enum LoginState {
    #[default]
    Idle,
    /// The code the service showed, to confirm at the link.
    Waiting {
        code: String,
        url: String,
    },
    /// A Subsonic or Jellyfin server named in the config, waiting for its
    /// password.
    /// Typed here and handed to the provider, which keeps it; it is never
    /// written to the config file.
    Password {
        server: String,
        username: String,
        typed: Secret,
        /// Whether an empty password keeps the one the provider holds for
        /// this user, kept from before the server moved.
        keeps: bool,
    },
    /// A setting the config has not got yet, typed here and written to
    /// it: the local folder, or a server and its user.
    Text {
        field: Field,
        typed: String,
    },
    /// The service wants authorising in the browser, at this link, and
    /// will hear back on its own: Spotify's callback port, or Plex's pin,
    /// which it asks plex.tv about until the page is approved. `opened`
    /// unless the page was left to be opened by hand: behind a proxy,
    /// which the browser does not go through, Plex's is only shown.
    Url {
        url: String,
        opened: bool,
    },
    /// The service wants the cookies of a signed-in browser tab, pasted
    /// out of the devtools: what is left once the sign-in window is closed,
    /// or where there is none. The provider takes what it needs.
    Secret {
        typed: Secret,
        /// Why that window could not open, once it was tried.
        no_window: Option<String>,
    },
    /// The cookies carried several accounts, or the account several
    /// profiles; the service wants one named.
    Accounts {
        choices: music::AccountChoices,
        selected: usize,
    },
    /// The service is working on it: nothing to type, nothing to press.
    Busy(String),
    Failed(String),
}

impl LoginState {
    /// Whether the keys are the sign-in's: typed into it, or stopping what
    /// it waits for. Before it starts and once it failed, nothing is lost
    /// by another box taking them.
    pub fn under_way(&self) -> bool {
        !matches!(self, LoginState::Idle | LoginState::Failed(_))
    }
}

/// What a `Text` prompt asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Folder,
    /// The address of this server.
    Server(Server),
    /// The user on this server.
    Username(Server),
}

impl Field {
    /// What is asked, of `service` when it is a server's.
    pub fn question(self, service: &str) -> String {
        match self {
            Field::Folder => "Where is your music?".into(),
            Field::Server(_) => format!("Which {service} server?"),
            Field::Username(_) => "Which user on it?".into(),
        }
    }

    /// Whether leaving it empty signs in by Quick Connect: Jellyfin then
    /// shows a code to approve from an app already signed in to it.
    pub fn quick_connect(self) -> bool {
        self == Field::Username(Server::Jellyfin)
    }

    fn label(self) -> &'static str {
        match self {
            Field::Folder => "folder",
            Field::Server(_) => "server",
            Field::Username(_) => "user",
        }
    }

    fn enter(self) -> &'static str {
        match self {
            Field::Folder => "Enter to read it",
            Field::Server(_) | Field::Username(_) => "Enter to continue",
        }
    }
}

/// A password in flight. Printed as dots: `Action` is logged at debug
/// level, and this travels in one.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(\u{2022}\u{2022}\u{2022})")
    }
}

/// The keys that leave a sign-in under way, on the screens that have nothing
/// to type into.
const LEAVE: &str = "Tab to change service, Esc to cancel.";

/// The link the browser was sent to, kept on screen: opening it is best
/// effort, and on a headless machine this is the only way through.
fn link_lines(url: &str) -> Vec<Line<'static>> {
    vec![
        Line::from(""),
        Line::from("If it did not open, go to:"),
        Line::from(""),
        Line::from(link(url)),
        Line::from(""),
    ]
}

fn link(url: &str) -> Span<'static> {
    Span::styled(
        url.to_owned(),
        Style::default().add_modifier(Modifier::UNDERLINED),
    )
}

/// The box the app itself speaks from: the sign-in, and a newer release.
pub(super) fn app_box() -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(" sonora-tui ")
}

pub fn render(frame: &mut Frame, area: Rect, state: &LoginState, service: &str, guest: bool) {
    let paragraph = Paragraph::new(lines(state, service, guest))
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true })
        .block(app_box());
    // As tall as the text once wrapped, borders included: counting the
    // lines cut the last one off whenever a long one wrapped.
    let width = BOX_WIDTH.min(area.width);
    let height = u16::try_from(paragraph.line_count(width)).unwrap_or(u16::MAX);
    let address = address(state);
    let rows = u16::try_from(address.line_count(area.width)).unwrap_or(u16::MAX);
    // The box and the address under it are centred as one. Where both do
    // not fit, the address is the one kept whole, over the box's last
    // rows: it can be the only way to the page.
    let block = centred(area, width, height.saturating_add(rows));
    let box_area = Rect { height, ..block };
    frame.render_widget(Clear, box_area);
    frame.render_widget(paragraph, box_area);
    let under = Rect {
        y: box_area.bottom().min(area.bottom().saturating_sub(rows)),
        height: rows,
        ..area
    };
    render_address(frame, under, address);
}

/// The address of a page to authorise at; nothing in any other state.
fn address(state: &LoginState) -> Paragraph<'static> {
    match state {
        LoginState::Url { url, .. } => Paragraph::new(link(url)).wrap(Wrap { trim: false }),
        _ => Paragraph::default(),
    }
}

/// A page's address goes on rows of its own under the box, from the
/// first column when it is wider than the screen, so that a drag across
/// it in the terminal copies the address and nothing else; inside the
/// box it would take the border with it. Copying it can be the only way
/// to the page: behind a proxy nothing opens it.
fn render_address(frame: &mut Frame, under: Rect, address: Paragraph) {
    let width = u16::try_from(address.line_width()).unwrap_or(u16::MAX);
    // Its rows whole, not only its own columns: a triple-click or a drag
    // over a row takes all of it.
    frame.render_widget(Clear, under);
    frame.render_widget(address, centred(under, width, under.height));
}

/// Above a page to authorise at, whose address goes under the box: see
/// `render_address`.
fn url_lines(opened: bool) -> Vec<Line<'static>> {
    if opened {
        vec![
            Line::from("Authorise in your browser — opening it now."),
            Line::from(""),
            Line::from("Waiting for the browser…"),
            Line::from(LEAVE),
            Line::from(""),
            Line::from("If it did not open, go to:"),
        ]
    } else {
        vec![
            Line::from("Waiting for authorisation…"),
            Line::from(LEAVE),
            Line::from(""),
            Line::from("Open this address in a browser:"),
        ]
    }
}

/// What the box says. `service` names what is being signed in to, and
/// `guest` whether it can be used without an account -- YouTube Music can.
fn lines(state: &LoginState, service: &str, guest: bool) -> Vec<Line<'static>> {
    match state {
        LoginState::Idle => start_lines(None, service, guest),
        LoginState::Failed(reason) => start_lines(Some(reason), service, guest),
        LoginState::Text { field, typed } => text_lines(*field, typed, service),
        LoginState::Url { opened, .. } => url_lines(*opened),
        LoginState::Secret { typed, no_window } => {
            secret_lines(typed, no_window.as_deref(), service)
        }
        LoginState::Accounts { choices, selected } => accounts_lines(choices, *selected),
        LoginState::Busy(what) => vec![Line::from(what.clone()), Line::from(""), Line::from(LEAVE)],
        LoginState::Waiting { code, url } => [
            // The browser is opened for them, but the link stays visible: the
            // open is best effort, and on a headless or locked-down machine
            // this is the only way through.
            vec![Line::from("Confirm in your browser — opening it now.")],
            link_lines(url),
            vec![
                Line::from(vec![
                    Span::raw("code: "),
                    Span::styled(code.clone(), Style::default().add_modifier(Modifier::BOLD)),
                ]),
                Line::from(""),
                Line::from("Waiting for confirmation…"),
                Line::from(LEAVE),
            ],
        ]
        .concat(),
        LoginState::Password {
            server,
            username,
            typed,
            keeps,
        } => [
            vec![
                Line::from(format!("Connect to {server}")),
                Line::from(""),
                Line::from(format!("as {username}")),
                Line::from(""),
                Line::from(vec![
                    Span::raw("password: "),
                    Span::styled(
                        "\u{2022}".repeat(typed.0.chars().count()),
                        Style::default().add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(""),
                Line::from("Enter to connect, Tab to change service, Esc to cancel."),
            ],
            keeps
                .then(|| Line::from("Leave it empty to keep the password you signed in with."))
                .into_iter()
                .collect(),
            vec![Line::from("Shift-Tab to change the user or the server.")],
        ]
        .concat(),
    }
}

/// Where Enter starts a sign-in: the first one, or again once one failed
/// for `failure`.
fn start_lines(failure: Option<&str>, service: &str, guest: bool) -> Vec<Line<'static>> {
    match failure {
        Some(reason) => {
            let mut lines = vec![
                Line::from("Sign-in failed"),
                Line::from(""),
                Line::from(reason.to_owned()),
                Line::from(""),
                Line::from("Enter to retry, Tab to change service, q to quit."),
            ];
            lines.extend(guest.then(|| Line::from("g to continue as a guest.")));
            lines
        }
        None => vec![
            Line::from(format!("Sign in to {service}")),
            Line::from(""),
            Line::from(if guest {
                "Press Enter to begin, or g to continue as a guest."
            } else {
                "Press Enter to begin."
            }),
            Line::from("Tab to change service."),
        ],
    }
}

fn text_lines(field: Field, typed: &str, service: &str) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(field.question(service)),
        Line::from(""),
        Line::from(vec![
            Span::raw(format!("{}: ", field.label())),
            Span::styled(
                typed.to_owned(),
                Style::default().add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from(format!(
            "{}, Tab to change service, Esc to cancel.",
            field.enter()
        )),
    ];
    if field.quick_connect() {
        lines.push(Line::from("Leave it empty to sign in by Quick Connect."));
    }
    if matches!(field, Field::Username(_)) {
        lines.push(Line::from("Shift-Tab to change the server."));
    }
    lines
}

/// The box to paste cookies in. The sign-in window is offered again, unless
/// it could not open: then why, as it will most likely not open now either.
fn secret_lines(typed: &Secret, no_window: Option<&str>, service: &str) -> Vec<Line<'static>> {
    vec![
        Line::from(format!("Paste the cookies of a tab signed in to {service}")),
        Line::from(""),
        Line::from("In the browser: devtools, Network, any request, Request Headers,"),
        Line::from("copy the Cookie line."),
        Line::from(""),
        Line::from(vec![
            Span::raw("cookies: "),
            Span::styled(
                format!("{} characters", typed.0.chars().count()),
                Style::default().add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from("Enter to send, Esc to cancel."),
        Line::from(match no_window {
            Some(why) => format!("No sign-in window: {why}."),
            None => "Enter with nothing pasted opens the sign-in window.".into(),
        }),
        Line::from("Tab with nothing pasted changes service."),
    ]
}

fn accounts_lines(choices: &music::AccountChoices, selected: usize) -> Vec<Line<'static>> {
    let question = match choices.kind {
        music::AccountKind::Session => "Which account?",
        music::AccountKind::Profile => "Which profile?",
        music::AccountKind::Server => "Which server?",
        music::AccountKind::Library => "Which library?",
    };
    let mut lines = vec![Line::from(question), Line::from("")];
    for (i, choice) in choices.accounts.iter().enumerate() {
        let mark = if i == selected { "> " } else { "  " };
        let detail = choice
            .detail
            .as_deref()
            .map(|d| format!(" — {d}"))
            .unwrap_or_default();
        let style = if i == selected {
            Style::default().add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        lines.push(Line::from(Span::styled(
            format!("{mark}{}{detail}", choice.name),
            style,
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from("↑/↓ to choose, Enter to pick,"));
    lines.push(Line::from(LEAVE));
    lines
}

/// How wide the sign-in box is drawn, at most.
pub(super) const BOX_WIDTH: u16 = 60;

#[cfg(test)]
mod tests {
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    use super::*;

    fn rendered(state: &LoginState) -> String {
        rendered_for(state, "TIDAL")
    }

    fn rendered_for(state: &LoginState, service: &str) -> String {
        rendered_at(state, service, 70, 12)
    }

    fn rendered_at(state: &LoginState, service: &str, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| render(frame, frame.area(), state, service, false))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn a_long_address_is_drawn_whole_on_a_short_screen() {
        // Behind a proxy, copying it is the only way to the page.
        let url = "https://app.plex.tv/auth#?clientID=3f9c2a1b7e4d4c0a9b8e6f5d2c1a0b9e\
                   &code=8x7y6z5w4v3u2t1s0r9q8p7o6&context%5Bdevice%5D%5Bproduct%5D=Sonora";
        // Three rows of address under a box of eight, then six: room for
        // both, then not, where the address is the one kept whole.
        for (opened, height, room) in [(true, 11, true), (false, 9, true), (false, 7, false)] {
            let state = LoginState::Url {
                url: url.into(),
                opened,
            };
            let text = rendered_at(&state, "Plex", 60, height);
            let rows: Vec<&str> = text.lines().collect();
            let at = rows.iter().position(|row| row.starts_with("https://"));
            let at = at.expect(&text);
            let copied: String = rows[at..].iter().map(|row| row.trim_end()).collect();
            assert_eq!(copied, url, "{text}");
            assert_eq!(rows[at - 1].contains('╰'), room, "{text}");
        }
    }

    #[test]
    fn waiting_shows_the_code_and_the_link() {
        // Both are needed: the link to open, the code to confirm. TIDAL's
        // link has the code in it; Jellyfin's is its server's address, and
        // the box is the only place to read the code.
        let text = rendered(&LoginState::Waiting {
            code: "482913".into(),
            url: "jellyfin.example.org".into(),
        });
        assert!(
            text.contains("code: 482913"),
            "user code must be visible:\n{text}"
        );
        assert!(
            text.contains("jellyfin.example.org"),
            "link must be visible:\n{text}"
        );
    }

    #[test]
    fn a_browser_link_stays_on_screen_in_case_it_did_not_open() {
        let url = "https://accounts.example/auth";
        let text = rendered(&LoginState::Url {
            url: url.into(),
            opened: true,
        });
        assert!(text.contains("opening it now"), "{text}");
        assert!(text.contains("If it did not open"), "{text}");
        assert!(text.contains("Waiting for the browser"), "{text}");
        // One that fits the screen is centred, as the box is.
        let (before, after) = text
            .lines()
            .find_map(|row| row.split_once(url))
            .expect(&text);
        let (before, after) = (before.chars().count(), after.chars().count());
        assert!(before.abs_diff(after) <= 1, "{text}");
    }

    #[test]
    fn a_sign_in_waiting_on_the_browser_names_the_keys_that_leave_it() {
        // Every other key does nothing there, q included.
        let url = || "https://accounts.example/auth".to_owned();
        let page = |opened| LoginState::Url { url: url(), opened };
        let code = LoginState::Waiting {
            code: "482913".into(),
            url: url(),
        };
        let contacted = LoginState::Busy("Contacting TIDAL…".into());
        for state in [page(true), page(false), code, contacted] {
            let text = rendered(&state);
            let named = "Tab to change service, Esc to cancel.";
            assert!(text.contains(named), "{text}");
        }
    }

    #[test]
    fn idle_prompts_the_user_to_begin() {
        let text = rendered(&LoginState::Idle);
        assert!(
            text.to_lowercase().contains("enter"),
            "idle must tell the user how to start:\n{text}"
        );
        // The failed screen says Enter too; this one names the service.
        assert!(text.contains("Sign in to TIDAL"), "{text}");
    }

    #[test]
    fn failure_shows_the_reason() {
        let text = rendered(&LoginState::Failed("network unreachable".into()));
        assert!(
            text.contains("network unreachable"),
            "reason must be shown:\n{text}"
        );
    }

    #[test]
    fn rendering_a_long_message_in_a_narrow_frame_does_not_panic() {
        let mut terminal = Terminal::new(TestBackend::new(12, 5)).unwrap();
        let state = LoginState::Failed("x".repeat(500));
        terminal
            .draw(|frame| render(frame, frame.area(), &state, "TIDAL", false))
            .unwrap();
    }

    #[test]
    fn a_typed_password_is_shown_as_dots_and_never_printed() {
        let state = LoginState::Password {
            server: "https://music.example.org".into(),
            username: "colin".into(),
            typed: Secret("hunter2".into()),
            keeps: false,
        };
        let text = rendered(&state);
        assert!(text.contains("music.example.org"), "{text}");
        assert!(
            text.contains(&"\u{2022}".repeat(7)),
            "one dot a letter:\n{text}"
        );
        assert!(
            !text.contains("hunter2"),
            "the password itself is not drawn"
        );
        assert!(
            !format!("{state:?}").contains("hunter2"),
            "nor does it reach the log through Debug"
        );
    }

    #[test]
    fn the_cookie_prompt_counts_what_was_pasted_rather_than_showing_it() {
        // A cookie header is a credential: the screen says how much is in
        // the box, never what.
        let text = rendered(&LoginState::Secret {
            typed: Secret("arl=abc123".into()),
            no_window: None,
        });
        assert!(text.contains("10 characters"), "{text}");
        assert!(!text.contains("abc123"), "the secret is not drawn:\n{text}");
        assert!(text.contains("Cookie"), "says what to copy:\n{text}");
    }

    #[test]
    fn the_cookie_prompt_offers_the_sign_in_window_again() {
        let text = rendered(&LoginState::Secret {
            typed: Secret::default(),
            no_window: None,
        });
        assert!(text.contains("Enter with nothing pasted"), "{text}");
    }

    #[test]
    fn the_account_prompt_marks_the_one_selected() {
        let choice = |id: &str, name: &str| music::AccountChoice {
            id: id.into(),
            name: name.into(),
            detail: Some("brand".into()),
        };
        let text = rendered(&LoginState::Accounts {
            choices: music::AccountChoices {
                kind: music::AccountKind::Session,
                accounts: vec![choice("1", "Colin"), choice("2", "Label")],
            },
            selected: 1,
        });
        assert!(text.contains("Which account?"), "{text}");
        assert!(text.contains("> Label"), "{text}");
        assert!(text.contains("  Colin"), "{text}");
        assert!(text.contains("Tab to change service"), "{text}");
    }

    #[test]
    fn a_family_plan_asks_for_a_profile_not_an_account() {
        let text = rendered(&LoginState::Accounts {
            choices: music::AccountChoices {
                kind: music::AccountKind::Profile,
                accounts: vec![music::AccountChoice {
                    id: "1".into(),
                    name: "Kid".into(),
                    detail: None,
                }],
            },
            selected: 0,
        });
        assert!(text.contains("Which profile?"), "{text}");
        assert!(text.contains("> Kid"), "{text}");
    }

    #[test]
    fn the_text_prompts_show_what_is_typed_and_what_for() {
        let text = rendered(&LoginState::Text {
            field: Field::Folder,
            typed: "~/Music".into(),
        });
        assert!(text.contains("~/Music"), "{text}");
        assert!(text.contains("Tab"), "says how to leave:\n{text}");
        let server = LoginState::Text {
            field: Field::Server(Server::Subsonic),
            typed: "https://".into(),
        };
        let text = rendered_for(&server, "Subsonic");
        assert!(text.contains("Which Subsonic server?"), "{text}");
        let text = rendered_for(&server, "Jellyfin");
        assert!(text.contains("Which Jellyfin server?"), "{text}");
    }

    #[test]
    fn a_url_prompt_shows_the_link_to_open() {
        let text = rendered(&LoginState::Url {
            url: "https://accounts.spotify.com/authorize?x=1".into(),
            opened: true,
        });
        assert!(text.contains("accounts.spotify.com"), "{text}");
    }
}
