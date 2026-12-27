use super::*;
use gpui::{Div, FontWeight, ObjectFit, Stateful, StyledImage, relative, rems};
use soloist::{Quality, Volume};
use theme::{artwork, photo};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Welcome,
    Appearance,
    Setup,
    Playing,
    Home,
    Settings,
    Audio,
    Display,
    Connection,
    About,
}
use Page::*;
#[derive(Clone)]
pub enum Choice {
    Go(Page),
    Back,
    Theme(Theme),
    Request(Action),
    Queue,
    Docs,
    Dim,
    Play(Control),
    Fullscreen,
    Compact,
}
const MINT: u32 = 0x96d9bd;
const MUTED: u32 = 0xb7c0bd;
fn stream_quality(state: Option<&Playback>) -> String {
    let Some(state) = state else {
        return "Waiting for Spotify".into();
    };
    match state.quality {
        Quality::Low => "Low",
        Quality::Normal => "Normal",
        Quality::High => "High",
        Quality::VeryHigh => "Very high",
        Quality::Lossless => {
            if let Some(depth) = state.source_bit_depth {
                return format!("Lossless · {depth}-bit source");
            }
            "Lossless"
        }
        Quality::Unknown => "Unavailable",
    }
    .into()
}

fn selects(key: &str) -> bool {
    matches!(key, "enter" | "return" | "select")
}

pub fn row() -> Div {
    div().flex().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
pub fn text(size: f32) -> Div {
    div()
        .text_size(rems(size / 16.))
        .line_height(rems(size * 1.35 / 16.))
}
fn hint() -> Div {
    text(16.).text_color(rgb(MUTED))
}
fn heading() -> Div {
    text(36.).font_weight(FontWeight::MEDIUM)
}
fn logo() -> gpui::Img {
    Theme::Contemporary.logo().w(rems(10.44)).h(rems(1.875))
}

impl Player {
    pub fn navigate(&mut self, page: Page) {
        self.scroll.set_offset(Default::default());
        self.page = page;
        self.queue_focus = None;
        self.cursor = if page == Playing {
            2
        } else if page == Appearance {
            Theme::ALL
                .iter()
                .position(|t| *t == self.theme)
                .unwrap_or_default()
        } else {
            0
        };
        self.message = None;
    }
    fn choose(&mut self, item: Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.last_input = std::time::Instant::now();
        let connected = matches!(self.screen, Screen::Player(_));
        match item {
            Choice::Back => {
                if self.queue_focus.take().is_none() {
                    self.navigate(match self.page {
                        Setup if matches!(self.screen, Screen::Connect | Screen::Checking) => Setup,
                        Setup => Appearance,
                        Appearance if !connected && !matches!(self.screen, Screen::Connect) => {
                            Welcome
                        }
                        Settings if !connected => Setup,
                        Appearance | Audio | Display | Connection | About => Settings,
                        Playing if window.viewport_size().width >= px(840.) => Home,
                        Welcome => Welcome,
                        _ => Playing,
                    });
                }
            }
            Choice::Go(page) => self.navigate(page),
            Choice::Theme(t) => {
                self.theme = t;
                self.preference_error = t.save().is_err();
                self.navigate(if connected { Playing } else { Setup });
            }
            Choice::Request(a) => {
                self.request(a, cx);
            }
            Choice::Play(c) => {
                self.navigate(Playing);
                self.request(Action::Control(c), cx);
            }
            Choice::Queue => {
                if let Screen::Player(s) = &self.screen {
                    self.show_queue(s.index, cx);
                }
            }
            Choice::Docs => {
                cx.open_url("https://developer.spotify.com/personal/documentation/soloist")
            }
            Choice::Dim => self.dim = !self.dim,
            Choice::Fullscreen => window.toggle_fullscreen(),
            Choice::Compact => {
                if !window.is_fullscreen() {
                    self.navigate(Playing);
                    let current = window.viewport_size();
                    window.resize(if current.width < px(540.) || current.height < px(264.) {
                        size(px(704.), px(264.))
                    } else {
                        size(px(360.), px(80.))
                    });
                }
            }
        }
        cx.notify();
    }

    pub fn target(&self, item: Choice, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut choices = self.choices.borrow_mut();
        let id = choices.len();
        let anchor = gpui::ScrollAnchor::for_handle(self.scroll.clone());
        choices.push((item.clone(), anchor.clone()));
        let active = if self.page == Playing {
            self.theme.style().active
        } else {
            MINT
        };
        row()
            .id(("choice", id))
            .anchor_scroll(Some(anchor))
            .justify_center()
            .min_h(px(40.))
            .min_w(px(40.))
            .rounded_sm()
            .border_2()
            .border_color(
                if self.keyboard_focus && self.cursor == id && self.queue_focus.is_none() {
                    rgb(active).into()
                } else {
                    gpui::transparent_black()
                },
            )
            .cursor_pointer()
            .hover(|d| d.opacity(0.82))
            .on_click(cx.listener(move |p, _, w, cx| {
                p.cursor = id;
                p.choose(item.clone(), w, cx)
            }))
    }
    fn button(&self, label: &'static str, item: Choice, cx: &mut Context<Self>) -> Stateful<Div> {
        self.target(item, cx)
            .px_4()
            .py_2()
            .bg(rgb(0x29302e))
            .child(text(16.).child(label))
    }
    fn primary(&self, label: &'static str, item: Choice, cx: &mut Context<Self>) -> Stateful<Div> {
        self.button(label, item, cx)
            .bg(rgb(MINT))
            .text_color(rgb(0x101514))
            .font_weight(FontWeight::BOLD)
    }
    fn handle_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.last_input = std::time::Instant::now();
        cx.notify();
        let k = &e.keystroke;
        let key = k.key.as_str();
        if selects(key)
            || matches!(
                key,
                "tab" | "up" | "down" | "left" | "right" | "q" | "s" | "h" | "t"
            )
        {
            self.keyboard_focus = true;
        }
        if key == "v"
            && (k.modifiers.platform || k.modifiers.control)
            && matches!(self.screen, Screen::Key)
        {
            self.navigate(Setup);
            self.request(Action::Paste, cx);
            return;
        }
        if matches!(key, "escape" | "backspace" | "browserback") {
            self.choose(Choice::Back, w, cx);
            return;
        }
        if let Screen::Player(s) = &self.screen {
            match key {
                "space" => return self.request(Action::Control(Self::toggle(s)), cx),
                "r" => return self.request(Action::Check, cx),
                "m" => return self.choose(Choice::Compact, w, cx),
                "s" => return self.navigate(Settings),
                "h" => return self.navigate(Home),
                "t" => return self.navigate(Appearance),
                "q" => {
                    let index = s.index;
                    self.page = Playing;
                    return self.show_queue(index, cx);
                }
                "up" | "down" if self.queue_focus.is_some() => {
                    let i = self.queue_focus.unwrap_or_default();
                    self.queue_focus = Some(if key == "up" {
                        i.saturating_sub(1)
                    } else {
                        (i + 1).min(s.queue.len())
                    });
                    return;
                }
                key if selects(key) && self.queue_focus.is_some() => {
                    if let Some(control) = self
                        .queue_focus
                        .and_then(|i| s.tracks().nth(i))
                        .and_then(Track::play)
                    {
                        self.choose(Choice::Play(control), w, cx)
                    }
                    return;
                }
                _ => {}
            }
        }
        let count = self.choices.borrow().len();
        if count == 0 {
            return;
        }
        match key {
            "left" | "up" => self.cursor = (self.cursor + count - 1) % count,
            "right" | "down" | "tab" => self.cursor = (self.cursor + 1) % count,
            key if selects(key) => {
                let selected = self.choices.borrow().get(self.cursor).cloned();
                if let Some((choice, _)) = selected {
                    self.choose(choice, w, cx)
                }
                return;
            }
            _ => return,
        }
        if self.page != Playing {
            self.choices.borrow()[self.cursor].1.scroll_to(w, cx);
        }
    }

    fn appearance(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let side = (width * 0.88 - 36.) / 3.;
        col()
            .gap_5()
            .child(logo())
            .child(heading().child("Choose your Hi-Fi"))
            .child(hint().child("You can change this anytime in Settings."))
            .child(row().gap_3().children(Theme::ALL.map(|theme| {
                let selected = self.theme == theme;
                self.target(Choice::Theme(theme), cx)
                    .flex_col()
                    .p_1()
                    .gap_2()
                    .flex_1()
                    .min_w_0()
                    .child(theme.preview().w_full().h(px(side * 0.56)))
                    .child(
                        row()
                            .justify_between()
                            .w_full()
                            .text_color(rgb(if selected { MINT } else { 0xf5f7f5 }))
                            .child(text(if width < 650. { 12. } else { 19. }).child(theme.name()))
                            .when(width > 720., |d| d.child(hint().child(theme.year()))),
                    )
            })))
            .child(
                row()
                    .justify_between()
                    .child(self.button("←  Back", Choice::Back, cx))
                    .child(hint().child("←  →    Choose      Enter    Select")),
            )
    }

    fn setup(&self, width: f32, height: f32, cx: &mut Context<Self>) -> Div {
        let button = |label, a, cx: &mut Context<Self>| self.button(label, Choice::Request(a), cx);
        let mut body = col().gap_4().flex_1().min_w_0();
        let mut actions = row().flex_wrap().gap_2();
        match self.screen {
            Screen::Checking => {
                return col()
                    .gap_5()
                    .items_center()
                    .child(logo())
                    .child(hint().child("Connecting to Soloist…"));
            }
            Screen::Install => {
                body = body
                    .child(heading().child("Set up Spotify Soloist"))
                    .child(hint().child(
                        "Install Spotify’s receiver for this user, or add soloist to your PATH.",
                    ));
                actions = actions
                    .child(self.primary("Install Soloist", Choice::Request(Action::Install), cx))
                    .child(button("Check again", Action::Check, cx));
            }
            Screen::Key => {
                body=body.child(heading().child("Connect Spotify"))
                    .child(text(19.).child("01    Scan the code or open Spotify’s dashboard."))
                    .child(text(19.).child("02    Create a Soloist API key with Premium. Copy it to this device and paste it here."));
                if self.key.is_some() {
                    body = body.child(
                        hint()
                            .text_color(rgb(MINT))
                            .child("••••••••    Key pasted. Saving replaces any stored key."),
                    );
                    actions = actions
                        .child(self.primary("Save and start", Choice::Request(Action::Save), cx))
                        .child(button("Paste again", Action::Paste, cx));
                } else {
                    actions = actions
                        .child(self.primary("Paste key", Choice::Request(Action::Paste), cx))
                        .child(button("Get API key ↗", Action::Dashboard, cx))
                        .child(button("Use saved key", Action::Start, cx));
                }
            }
            Screen::Connect => {
                return col()
                    .items_center()
                    .gap_3()
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .child(hint().text_color(rgb(MINT)).child("●   Ready to play"))
                            .child(self.button("⚙   Settings", Choice::Go(Settings), cx)),
                    )
                    .child(
                        photo!("ready")
                            .size(px((height * 0.4).min(width * 0.7)))
                            .rounded_full(),
                    )
                    .child(heading().child(if self.owned {
                        "Phonaris"
                    } else {
                        "Spotify Connect"
                    }))
                    .child(hint().child(if self.owned {
                        "Open Spotify on the same network and choose Phonaris in Devices."
                    } else {
                        "Choose your Soloist receiver in Spotify’s devices menu."
                    }))
                    .child(
                        row()
                            .gap_2()
                            .flex_wrap()
                            .child(button("Check connection", Action::Check, cx))
                            .when(self.owned, |d| {
                                d.child(button("Stop and change key", Action::ChangeKey, cx))
                            }),
                    );
            }
            Screen::Unavailable => {
                body = body
                    .child(heading().child("Check Spotify Soloist"))
                    .child(hint().child("If Soloist is running, start it with --ws 127.0.0.1:0."));
                actions = actions
                    .child(button("Refresh", Action::Check, cx))
                    .child(button("Reconnect", Action::Start, cx));
            }
            Screen::Player(_) => unreachable!(),
        }
        // Keep each QR module and its quiet zone aligned to whole pixels.
        let side = ((width * 0.29).min(height * 0.53) / 37.)
            .clamp(5., 12.)
            .floor()
            * 37.;
        col()
            .gap_6()
            .child(logo())
            .child(
                row()
                    .gap_6()
                    .when(width < 760., |d| d.flex_col())
                    .child(body.child(actions))
                    .when(matches!(self.screen, Screen::Key), |d| {
                        d.child(artwork!("dashboard").size(px(side)).flex_shrink_0())
                    }),
            )
            .child(row().child(self.button("←  Back", Choice::Back, cx)))
    }

    fn settings(
        &self,
        s: Option<&Playback>,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut content = col().gap_4();
        let title = match self.page {
            Settings => {
                let mut menu = col().flex_1().gap_1();
                for (page, name, value) in [
                    (Appearance, "Appearance", self.theme.name().to_owned()),
                    (Audio, "Audio", stream_quality(s)),
                    (
                        Display,
                        "Display",
                        if self.dim {
                            "Dim after 10 min"
                        } else {
                            "Always on"
                        }
                        .into(),
                    ),
                    (Connection, "Connection", "Spotify connected".into()),
                    (About, "About", "Phonaris & Soloist".into()),
                ] {
                    if page == Connection && s.is_none() {
                        continue;
                    }
                    menu = menu.child(
                        self.target(Choice::Go(page), cx)
                            .justify_between()
                            .px_4()
                            .h(rems(3.625))
                            .bg(rgb(0x202624))
                            .child(text(19.).child(name))
                            .child(hint().child(format!("{value}    ›"))),
                    );
                }
                content = content.child(row().gap_10().child(menu).when(width >= 840., |d| {
                    d.child(
                        col()
                            .w(relative(0.39))
                            .gap_3()
                            .child(self.theme.preview().w_full().h(px(width * 0.19)))
                            .child(
                                row()
                                    .justify_between()
                                    .child(text(20.).child(format!("{} Hi-Fi", self.theme.name())))
                                    .child(hint().text_color(rgb(MINT)).child(self.theme.year())),
                            )
                            .child(hint().child("Saved on this device for all accounts.")),
                    )
                }));
                "Settings"
            }
            Audio => {
                if let Some(volume) = s.and_then(|s| s.volume) {
                    let adjust = |delta: i16| {
                        let level = (i16::from(volume.into_inner()) + delta).clamp(0, 100);
                        let v = Volume::try_new(level as u8).expect("clamped volume");
                        Choice::Request(Action::Control(Control::SetVolume(v)))
                    };
                    content = content.child(
                        row()
                            .gap_3()
                            .child(text(20.).child("Output volume"))
                            .child(self.button("−", adjust(-5), cx))
                            .child(text(20.).child(format!("{volume}%")))
                            .child(self.button("+", adjust(5), cx)),
                    );
                }
                let receiver = if self.owned {
                    "Phonaris"
                } else {
                    "your Soloist receiver"
                };
                content=content.child(col().p_4().gap_1().bg(rgb(0x202624))
                    .child(hint().child("Current stream"))
                    .child(text(28.).text_color(rgb(MINT)).child(stream_quality(s))))
                    .child(text(20.).child("Change quality in Spotify Connect"))
                    .child(hint().child(format!("1. Play a song in Spotify on your phone. Open Devices and select {receiver}.")))
                    .child(hint().child("2. Tap Change quality settings and choose an available level."))
                    .child(hint().child("This readout updates when Soloist reports a new stream quality."));
                "Audio"
            }
            Display => {
                content = content.child(
                    row()
                        .flex_wrap()
                        .gap_3()
                        .child(self.button(
                            if window.is_fullscreen() {
                                "Exit full screen"
                            } else {
                                "Full screen"
                            },
                            Choice::Fullscreen,
                            cx,
                        ))
                        .child(self.button(
                            if self.dim {
                                "Dim after 10 min   ✓"
                            } else {
                                "Dim after 10 min"
                            },
                            Choice::Dim,
                            cx,
                        ))
                        .when(s.is_some() && !window.is_fullscreen(), |d| {
                            d.child(self.button("Mini player", Choice::Compact, cx))
                        }),
                );
                "Display"
            }
            Connection => {
                content = content
                    .child(
                        text(22.)
                            .text_color(rgb(MINT))
                            .child("●   Spotify connected"),
                    )
                    .child(hint().child(if self.owned {
                        "Phonaris manages this Soloist receiver."
                    } else {
                        "An external Soloist receiver is running. Stop it before changing the key."
                    }))
                    .child(
                        row()
                            .gap_3()
                            .child(self.button("Refresh", Choice::Request(Action::Check), cx))
                            .when(self.owned, |d| {
                                d.child(self.button(
                                    "Stop and change key",
                                    Choice::Request(Action::ChangeKey),
                                    cx,
                                ))
                            }),
                    );
                "Connection"
            }
            About => {
                content=content.child(logo()).child(text(22.).child(concat!("Phonaris   ",env!("CARGO_PKG_VERSION"))))
                    .child(hint().child("A native Hi-Fi interface for Spotify Connect. Built with Rust and GPUI for Apple Silicon macOS and x86-64 Linux."))
                    .child(text(22.).mt_3().child("Spotify Soloist"))
                    .child(hint().child("Spotify’s local receiver handles sign-in, streaming and audio output. Phonaris sends playback commands over a local WebSocket. Soloist requires Spotify Premium."))
                    .child(row().child(self.button("Soloist documentation ↗",Choice::Docs,cx)));
                "About"
            }
            _ => unreachable!(),
        };
        col()
            .gap_5()
            .child(heading().child(title))
            .child(content)
            .child(
                row()
                    .gap_2()
                    .child(self.button("←  Back", Choice::Back, cx))
                    .when(s.is_some(), |d| {
                        d.child(self.button("Now playing", Choice::Go(Playing), cx))
                    }),
            )
    }
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        let zoom = if matches!(self.page, Playing | Home) {
            1.
        } else {
            (width / 1152.).min(height / 648.).max(1.)
        };
        window.set_rem_size(px(16. * zoom));
        self.choices.borrow_mut().clear();
        self.bar.update(cx, |bar, _| bar.visible = false);
        let root = Theme::Contemporary
            .base()
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|p, _, _, cx| {
                if p.keyboard_focus {
                    p.keyboard_focus = false;
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(Self::handle_key))
            .on_mouse_move(cx.listener(|p, _, _, cx| {
                if p.dim && p.last_input.elapsed().as_secs() >= 600 {
                    cx.notify()
                }
                p.last_input = std::time::Instant::now();
            }));
        let body = match (&self.screen, self.page) {
            (Screen::Player(s), Playing) if width >= 840. && height >= 475. => {
                self.receiver(s, width, height, cx)
            }
            (Screen::Player(s), Playing) => self
                .theme
                .base()
                .size_full()
                .child(self.playback(s, window, cx)),
            (_, Welcome) => div()
                .size_full()
                .relative()
                .child(
                    photo!("welcome")
                        .absolute()
                        .size_full()
                        .object_fit(ObjectFit::Fill),
                )
                .child(
                    col()
                        .absolute()
                        .left(px(width * 0.08))
                        .top(px(height * 0.29))
                        .gap(px(height * 0.05))
                        .child(logo().w(px(width * 0.45)).h(px(width * 0.08)))
                        .child(
                            text((width * 0.025 / zoom).max(15.))
                                .child("High fidelity. Low overhead."),
                        )
                        .child(
                            row().child(
                                self.primary("Get Started", Choice::Go(Appearance), cx)
                                    .w(px((width * 0.16).max(135.)))
                                    .h(px((height * 0.08).max(44.))),
                            ),
                        ),
                ),
            _ => {
                let content = match (&self.screen, self.page) {
                    (_, Appearance) => self.appearance(width, cx),
                    (Screen::Player(s), Home) => self.home(s, width, height, cx),
                    (Screen::Player(s), _) => self.settings(Some(s), width, window, cx),
                    (Screen::Connect, Settings | About | Audio | Display) => {
                        self.settings(None, width, window, cx)
                    }
                    _ => self.setup(width, height, cx),
                };
                div()
                    .size_full()
                    .relative()
                    .child(
                        photo!("contemporary")
                            .absolute()
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    )
                    .child(
                        col()
                            .id("surface")
                            .track_scroll(&self.scroll)
                            .relative()
                            .size_full()
                            .overflow_y_scroll()
                            .child(
                                col()
                                    .min_h_full()
                                    .flex_shrink_0()
                                    .justify_center()
                                    .px(px(width * 0.055))
                                    .py_5()
                                    .gap_3()
                                    .child(content)
                                    .when(self.preference_error, |d| {
                                        d.child(hint().child("Theme could not be saved."))
                                    })
                                    .when_some(self.message.clone(), |d, m| {
                                        d.child(hint().text_color(rgb(MINT)).child(m))
                                    })
                                    .when_some(
                                        self.progress
                                            .filter(|_| !matches!(self.screen, Screen::Checking)),
                                        |d, m| d.child(hint().child(m)),
                                    ),
                            ),
                    )
            }
        };
        if self.cursor >= self.choices.borrow().len() {
            self.cursor = 0;
        }
        root.child(body).when(
            self.dim && self.last_input.elapsed().as_secs() >= 600,
            |d| d.child(div().absolute().inset_0().bg(gpui::rgba(0x000000b0))),
        )
    }
}

#[test]
fn remote_select_and_keyboard_enter_activate_the_same_choice() {
    for key in ["select", "return", "enter"] {
        assert!(selects(key));
    }
    for key in ["tab", "left", "space", "escape"] {
        assert!(!selects(key));
    }
}
