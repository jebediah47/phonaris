use super::*;
use display::display_title;
use gpui::{Div, FontWeight, ObjectFit, Stateful, StyledImage, relative, rems};
use soloist::{Quality, Volume};
use theme::{Theme::*, artwork, photo};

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
    Storage,
    Library,
    Playlist,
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
    OpenPlaylist(usize),
    OpenLikedSongs,
    PlayLikedSongs,
    RetryPlaylist,
    PlaylistSearch(playlist::SearchAction),
    Dashboard,
    PasteClient,
    LinkLibrary,
    UnlinkLibrary,
    CancelLogin,
    LoadPlaylists(usize),
    ClearCache,
    TvMode,
    OnScreenKeyboard,
    Fullscreen,
    Compact,
}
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

const TV_WIDTH: f32 = 840.;
const TV_HEIGHT: f32 = 475.;

fn widescreen(tv_mode: bool, viewport: gpui::Size<gpui::Pixels>) -> bool {
    tv_mode || (viewport.width >= px(TV_WIDTH) && viewport.height >= px(TV_HEIGHT))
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
impl Theme {
    fn hint(self) -> Div {
        text(if self == Millennium { 14. } else { 16. }).text_color(rgb(self.style().secondary))
    }
    pub fn heading(self, label: &str, width: f32, size: f32) -> Div {
        if self == Millennium {
            let cells = label.chars().count() as f32 * 24.;
            let unit = (size / 32.).min(width / cells).max(0.7);
            display_title(self, label, width + 1., unit).w(px(width.min(cells * unit)))
        } else {
            div()
                .font_weight(if self == Vintage {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_size(px(size))
                .line_height(px(size * 1.24))
                .child(label.to_owned())
        }
    }
    fn brand(self) -> gpui::Img {
        self.logo().w(rems(10.44)).h(rems(1.875))
    }
}

impl Player {
    pub fn deck(&self, content: Div, footer: Div, w: f32, h: f32) -> Div {
        let t = self.theme;
        let digital = t == Millennium;
        let height = h.max(440.);
        let inset = px((w * 0.055).max(16.));
        let strip = height * if digital { 0.20 } else { 0.16 };
        col()
            .relative()
            .flex_shrink_0()
            .min_h(px(height))
            .child(t.panel().absolute().size_full().object_fit(ObjectFit::Fill))
            .child(
                col()
                    .relative()
                    .when(h >= 160., |d| d.justify_center())
                    .flex_grow(1.)
                    .min_h(px(height - strip))
                    .px(inset)
                    .pt(px(height * if digital { 0.07 } else { 0.04 }))
                    .pb(px(height * 0.045))
                    .child(content)
                    .when(self.preference_error, |d| {
                        d.child(t.hint().child("Settings could not be saved."))
                    })
                    .when_some(self.message.clone(), |d, m| {
                        d.child(t.hint().text_color(rgb(t.style().active)).child(m))
                    })
                    .when_some(
                        self.progress.filter(|_| {
                            !matches!(self.screen, Screen::Checking | Screen::Player(_))
                        }),
                        |d, m| d.child(t.hint().child(m)),
                    ),
            )
            .child(
                row()
                    .relative()
                    .min_h(px(strip))
                    .px(inset)
                    .py_2()
                    .when(t == Vintage, |d| {
                        d.border_t_1().border_color(rgb(t.divider()))
                    })
                    .child(footer.w_full().flex_wrap().gap_2()),
            )
    }

    pub fn navigate(&mut self, page: Page) {
        if self.page == Playlist && page != Playlist {
            self.playlist_view = None;
            if self.playlist_playback.take().is_some() {
                self.progress = None;
            }
        }
        self.scroll.set_offset(Default::default());
        self.page = page;
        self.cache_message = None;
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

    pub fn ensure_tv_size(&self, window: &mut Window) {
        let current = window.viewport_size();
        if self.tv_mode
            && !window.is_fullscreen()
            && (current.width < px(TV_WIDTH) || current.height < px(TV_HEIGHT))
        {
            window.resize(size(
                current.width.max(px(TV_WIDTH)),
                current.height.max(px(TV_HEIGHT)),
            ));
        }
    }

    fn choose(&mut self, item: Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.last_input = std::time::Instant::now();
        let connected = matches!(self.screen, Screen::Player(_));
        match item {
            Choice::Back => {
                if self.page == Playlist {
                    self.close_playlist();
                } else if self.queue_focus.take().is_none() {
                    self.navigate(match self.page {
                        Setup if matches!(self.screen, Screen::Connect | Screen::Checking) => Setup,
                        Setup => Appearance,
                        Appearance if !connected && !matches!(self.screen, Screen::Connect) => {
                            Welcome
                        }
                        Settings if !connected => Setup,
                        Library => Home,
                        Appearance | Audio | Display | Connection | About | Storage => Settings,
                        Playing if widescreen(self.tv_mode, window.viewport_size()) => Home,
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
                if self.progress.is_none() {
                    self.navigate(Playing);
                    self.request(Action::Control(c), cx);
                }
            }
            Choice::OpenPlaylist(index) => self.open_playlist(Some(index), cx),
            Choice::OpenLikedSongs => self.open_playlist(None, cx),
            Choice::PlayLikedSongs => self.play_liked_songs(cx),
            Choice::RetryPlaylist => self.load_playlist(cx),
            Choice::PlaylistSearch(action) => self.update_playlist_search(action),
            Choice::Queue => {
                if let Screen::Player(s) = &self.screen {
                    self.show_queue(s.index, cx);
                }
            }
            Choice::Docs => {
                cx.open_url("https://developer.spotify.com/personal/documentation/soloist")
            }
            Choice::Dim => self.dim = !self.dim,
            Choice::Dashboard => cx.open_url("https://developer.spotify.com/dashboard"),
            Choice::PasteClient => self.library.paste(cx),
            Choice::LinkLibrary => {
                self.playlist_scroll.set_offset(Default::default());
                self.library.connect(self.tv_mode, cx);
            }
            Choice::UnlinkLibrary => self.library.unlink(cx),
            Choice::CancelLogin => self.library.cancel(),
            Choice::LoadPlaylists(offset) => {
                if offset == 0 {
                    self.playlist_scroll.set_offset(Default::default());
                }
                self.library.fetch(offset, None, cx);
            }
            Choice::ClearCache => self.clear_cache(cx),
            Choice::TvMode => {
                self.tv_mode = !self.tv_mode;
                self.preference_error = preferences::save_tv_mode(self.tv_mode).is_err();
                self.ensure_tv_size(window);
            }
            Choice::OnScreenKeyboard => {
                self.on_screen_keyboard = !self.on_screen_keyboard;
                self.preference_error =
                    preferences::save_on_screen_keyboard(self.on_screen_keyboard).is_err();
            }
            Choice::Fullscreen => window.toggle_fullscreen(),
            Choice::Compact => {
                if !self.tv_mode && !window.is_fullscreen() {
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
        let active = self.theme.style().active;
        row()
            .id(("choice", id))
            .anchor_scroll(Some(anchor))
            .justify_center()
            .min_h(px(40.))
            .min_w(px(40.))
            .rounded_sm()
            .border_2()
            .border_color(
                if self.keyboard_focus
                    && self.cursor == id
                    && self.queue_focus.is_none()
                    && self
                        .playlist_view
                        .as_ref()
                        .is_none_or(|view| view.focused_track.is_none())
                {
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
    pub fn button(
        &self,
        label: &'static str,
        item: Choice,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = self.theme;
        let key = match t {
            Vintage => Some(artwork!("vintage-key")),
            Millennium => Some(artwork!("millennium-key")),
            Contemporary => None,
        };
        self.target(item, cx)
            .relative()
            .px_4()
            .py_2()
            .when(t == Contemporary, |d| d.bg(rgb(0x29302e)))
            .when_some(key, |d, key| {
                d.child(
                    key.absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Fill),
                )
            })
            .child(
                t.label(label)
                    .relative()
                    .text_size(rems(if t == Millennium { 0.81 } else { 1. })),
            )
    }
    fn primary(&self, label: &'static str, item: Choice, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.theme;
        self.button(label, item, cx)
            .when(t == Contemporary, |d| {
                d.bg(rgb(t.style().active))
                    .text_color(rgb(t.style().surface))
            })
            .when(t == Vintage, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_1()
                        .h(px(3.))
                        .w(px(25.))
                        .bg(rgb(t.style().active)),
                )
            })
            .when(t == Millennium, |d| d.text_color(rgb(t.style().active)))
            .font_weight(FontWeight::BOLD)
    }
    fn handle_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.last_input = std::time::Instant::now();
        cx.notify();
        let k = &e.keystroke;
        let key = k.key.as_str();
        if self.page == Playlist && self.handle_playlist_search_key(k, w, cx) {
            return;
        }
        if selects(key)
            || matches!(
                key,
                "tab" | "up" | "down" | "left" | "right" | "q" | "s" | "h" | "t"
            )
        {
            self.keyboard_focus = true;
        }
        if self.keyboard_focus && (key == "space" || selects(key)) {
            let toggle = self
                .choices
                .borrow()
                .get(self.cursor)
                .and_then(|(choice, _)| {
                    matches!(choice, Choice::TvMode | Choice::OnScreenKeyboard)
                        .then(|| choice.clone())
                });
            if let Some(toggle) = toggle {
                if !e.is_held {
                    self.choose(toggle, w, cx);
                }
                return;
            }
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
        if self.page == Playlist && self.handle_playlist_key(key, w, cx) {
            return;
        }
        if let Screen::Player(s) = &self.screen {
            match key {
                "space" => return self.request(Action::Control(Self::toggle(s)), cx),
                "r" => return self.request(Action::Check, cx),
                "m" => return self.choose(Choice::Compact, w, cx),
                "s" => return self.navigate(Settings),
                "h" if self.page == Playlist => return self.close_playlist(),
                "h" => return self.navigate(Home),
                "t" => return self.navigate(Appearance),
                "q" => {
                    let index = s.index;
                    if self.page != Playing {
                        self.navigate(Playing);
                    }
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
            let choices = self.choices.borrow();
            let (choice, anchor) = &choices[self.cursor];
            if matches!(choice, Choice::OpenLikedSongs) {
                self.playlist_scroll.scroll_to_item(0);
            } else if let Choice::OpenPlaylist(index) = *choice {
                self.playlist_scroll.scroll_to_item(index + 1);
                if index + 1 == self.library.items(&self.playlists).len()
                    && self.library.message.is_none()
                    && let Some(offset) = self.library.next_offset()
                {
                    self.library.fetch(offset, None, cx);
                }
            }
            anchor.scroll_to(w, cx);
        }
    }

    fn tv_checkbox(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let style = self.theme.style();
        self.target(Choice::TvMode, cx)
            .gap_2()
            .px_3()
            .py_2()
            .bg(rgb(style.surface))
            .child(
                row()
                    .justify_center()
                    .size(rems(1.35))
                    .rounded_sm()
                    .border_2()
                    .border_color(rgb(style.active))
                    .when(self.tv_mode, |d| {
                        d.bg(rgb(style.active))
                            .text_color(rgb(style.surface))
                            .child(
                                text(17.)
                                    .font_family("Manrope")
                                    .font_weight(FontWeight::BOLD)
                                    .child("✓"),
                            )
                    }),
            )
            .child(text(17.).child("TV mode"))
    }

    fn welcome(&self, w: f32, h: f32, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let (x, y, width) = match t {
            Contemporary => (0.08, 0.28, 0.45),
            Vintage => (0.22, 0.21, 0.41),
            Millennium => (0.135, 0.07, 0.41),
        };
        let logo = if t == Millennium {
            artwork!("millennium-bronze-logo")
        } else {
            t.logo()
        };
        let size = (width * w).min(h * 0.95);
        div()
            .size_full()
            .relative()
            .child(
                t.welcome()
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            )
            .child(
                col()
                    .absolute()
                    .left(px(w * x))
                    .top(px(h * y))
                    .gap(px(h * if t == Contemporary { 0.05 } else { 0.025 }))
                    .child(logo.w(px(size)).h(px(size * 0.18)))
                    .child(
                        text(if t == Contemporary { 27. } else { 18. })
                            .when(t != Contemporary, |d| d.text_color(rgb(0x241f19)))
                            .child("High fidelity. Low overhead."),
                    )
                    .child(
                        row()
                            .gap_3()
                            .when(w < 550., |d| d.flex_col().items_start())
                            .child(
                                self.primary("Get Started", Choice::Go(Appearance), cx)
                                    .w(px((w * 0.18).max(145.)))
                                    .min_h(px(h * 0.085)),
                            )
                            .child(self.tv_checkbox(cx)),
                    )
                    .when(self.preference_error, |d| {
                        d.child(
                            text(16.)
                                .bg(rgb(t.style().surface))
                                .child("Settings could not be saved."),
                        )
                    }),
            )
    }

    fn appearance(&self, w: f32, h: f32, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let side = (w * 0.88 - 36.) / 3.;
        let style = t.style();
        let previews = row().gap_3().children(Theme::ALL.map(|theme| {
            let selected = t == theme;
            self.target(Choice::Theme(theme), cx)
                .flex_col()
                .p_1()
                .gap_2()
                .flex_1()
                .min_w_0()
                .child(theme.preview().w_full().h(px((side * 0.56).min(h * 0.32))))
                .when(t != Vintage, |preview| {
                    preview.child(
                        row()
                            .justify_between()
                            .w_full()
                            .when(t == Millennium, |d| d.bg(rgb(t.selection())).p_2())
                            .text_color(rgb(if selected { style.active } else { style.text }))
                            .child(
                                text(if w < 650. {
                                    11.
                                } else if t == Millennium {
                                    14.
                                } else {
                                    19.
                                })
                                .truncate()
                                .child(theme.name()),
                            )
                            .when(w > 720., |d| {
                                d.child(t.hint().font_family(style.clock).child(theme.year()))
                            }),
                    )
                })
        }));
        let body = col()
            .gap_4()
            .when(t != Millennium, |d| d.child(t.brand()))
            .child(
                row()
                    .justify_between()
                    .child(t.heading("Choose your Hi-Fi", w * 0.69, (w * 0.042).max(24.)))
                    .when(t == Millennium && w > 700., |d| d.child(t.brand())),
            )
            .child(t.hint().child("You can change this anytime in Settings."))
            .child(previews)
            .when(t == Vintage, |d| {
                let selected = Theme::ALL.iter().position(|v| *v == t).unwrap_or_default();
                let index = if self.keyboard_focus && self.cursor < 3 {
                    self.cursor
                } else {
                    selected
                };
                d.child(
                    row()
                        .relative()
                        .h(rems(3.9))
                        .child(
                            artwork!("dial")
                                .absolute()
                                .size_full()
                                .object_fit(ObjectFit::Fill),
                        )
                        .children(Theme::ALL.map(|theme| {
                            col()
                                .relative()
                                .flex_1()
                                .px_3()
                                .child(
                                    row()
                                        .justify_between()
                                        .child(t.label(theme.name()))
                                        .when(w > 580., |d| d.child(t.label(theme.year()))),
                                )
                                .child(row().justify_between().items_end().children((0..30).map(
                                    |i| {
                                        div()
                                            .w(px(1.))
                                            .h(px(if i % 5 == 0 { 14. } else { 7. }))
                                            .bg(rgb(0x6a4621))
                                    },
                                )))
                        }))
                        .child(
                            div()
                                .absolute()
                                .left(relative((index as f32 + 0.5) / 3.))
                                .w(px(3.))
                                .h_full()
                                .bg(rgb(style.active)),
                        ),
                )
            });
        self.deck(
            body,
            row()
                .justify_between()
                .child(self.button("←  Back", Choice::Back, cx))
                .child(t.hint().child("←  →    Choose      Enter    Select")),
            w,
            h,
        )
    }

    fn meter(width: f32, stage: usize) -> Div {
        let height = width * 0.3235;
        let needle = gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let at = |x, y| bounds.origin + gpui::point(px(width * x), px(height * y));
                let (start, end) = match stage {
                    0 => (at(0.145, 0.56), at(0.22, 0.97)),
                    1 => (at(0.5, 0.27), at(0.5, 0.97)),
                    _ => (at(0.855, 0.56), at(0.78, 0.97)),
                };
                let mut path = gpui::PathBuilder::stroke(px((width * 0.006).max(2.)));
                path.move_to(start);
                path.line_to(end);
                if let Ok(p) = path.build() {
                    window.paint_path(p, rgb(Vintage.style().active))
                }
            },
        );
        div()
            .relative()
            .w(px(width))
            .h(px(height))
            .flex_shrink_0()
            .child(photo!("vintage-meter").absolute().size_full())
            .child(needle.absolute().size_full())
            .children(
                ["GET KEY", "PASTE", "READY"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, label)| {
                        div()
                            .absolute()
                            .left(relative([0.04, 0.4, 0.76][i]))
                            .w(relative(0.2))
                            .text_center()
                            .top(relative(if i == 1 { 0.09 } else { 0.37 }))
                            .font_family("Archivo Narrow")
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(if stage == i {
                                Vintage.style().active
                            } else {
                                Vintage.style().text
                            }))
                            .text_size(px((width * 0.035).max(10.)))
                            .line_height(px(height * 0.16))
                            .child(label)
                    }),
            )
    }

    fn segments(lit: usize) -> Div {
        row().gap(px(2.)).children((0..42).map(|i| {
            div().h(rems(0.8)).flex_1().bg(rgb(if i < lit {
                Millennium.style().active
            } else {
                0x304550
            }))
        }))
    }

    fn setup(&self, w: f32, h: f32, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let active = t.style().active;
        let button = |label, a, cx: &mut Context<Self>| self.button(label, Choice::Request(a), cx);
        let mut actions = row().gap_2().flex_wrap();
        let size = (w * 0.041).clamp(23., 76.);
        let heading = |label| t.heading(label, w * if w < 760. { 0.89 } else { 0.48 }, size);
        let mut body = col().gap_4().justify_center().min_w_0();
        match self.screen {
            Screen::Checking => {
                body = body
                    .items_center()
                    .child(t.brand())
                    .child(t.hint().child("Connecting to Soloist…"))
            }
            Screen::Install => {
                body = body
                    .child(t.brand())
                    .child(heading("Set up Spotify Soloist"))
                    .child(t.hint().child(
                        "Install Spotify’s receiver for this user, or add soloist to your PATH.",
                    ));
                actions = actions
                    .child(self.primary("Install Soloist", Choice::Request(Action::Install), cx))
                    .child(button("Check again", Action::Check, cx));
            }
            Screen::Key => {
                let side = ((w * 0.295).min(h * 0.53) / 37.).max(5.).floor() * 37.;
                let zoom = (w / 1152.).min(h / 648.).max(1.);
                let copy_width = w * 0.89 - if w < 760. { 0. } else { side + 24. * zoom };
                body = body.w(px(copy_width));
                let pasted = self.key.is_some();
                body = body
                    .when(t != Millennium, |d| d.child(t.brand()))
                    .child(heading("Connect Spotify"));
                if pasted {
                    body = body
                        .child(text(20.).child("Save the key to start Phonaris."))
                        .child(
                            t.hint()
                                .child("This replaces any key already saved on this device."),
                        );
                    actions = actions
                        .child(self.primary("Save and start", Choice::Request(Action::Save), cx))
                        .child(button("Paste again", Action::Paste, cx));
                } else {
                    for (n, step) in [
                        (
                            "01",
                            if self.tv_mode {
                                "Scan the code with your phone to open the Soloist dashboard."
                            } else {
                                "Scan the code or select Get API key to open the Soloist dashboard."
                            },
                        ),
                        (
                            "02",
                            "Create a key with Spotify Premium. Copy it to this device and select Paste key.",
                        ),
                    ] {
                        body = body.child(
                            row()
                                .items_start()
                                .gap_4()
                                .child(
                                    text(17.)
                                        .text_color(rgb(active))
                                        .font_family(t.style().clock)
                                        .child(n),
                                )
                                .child(
                                    text(if t == Millennium { 15. } else { 18. })
                                        .w(px(copy_width - 56. * zoom))
                                        .min_w_0()
                                        .child(step),
                                ),
                        );
                    }
                    actions = actions
                        .child(self.primary("Paste key", Choice::Request(Action::Paste), cx))
                        .when(!self.tv_mode, |d| {
                            d.child(button("Get API key ↗", Action::Dashboard, cx))
                        })
                        .child(button("Use saved key", Action::Start, cx));
                }
                if t == Vintage {
                    body = body.child(Self::meter(
                        (w * 0.46).min(h * 0.9).max(240.),
                        usize::from(pasted),
                    ))
                }
                if t == Millennium {
                    body = body.child(Self::segments(if pasted { 28 } else { 2 }));
                }
                let panel = col()
                    .relative()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .w(px(side))
                    .h(px(side))
                    .flex_shrink_0();
                let panel = if pasted {
                    panel
                        .when(t == Vintage, |d| {
                            d.child(
                                artwork!("dial")
                                    .absolute()
                                    .size_full()
                                    .object_fit(ObjectFit::Fill),
                            )
                        })
                        .child(t.key_icon().relative().size(px(side * 0.19)))
                        .child(
                            t.heading("Key pasted", side * 0.85, side * 0.085)
                                .relative()
                                .text_center(),
                        )
                        .child(
                            text(19.)
                                .relative()
                                .text_color(rgb(active))
                                .child("••••  ••••  ••••"),
                        )
                } else {
                    panel.child(artwork!("dashboard").size(px(side)))
                };
                body = row()
                    .gap_6()
                    .justify_between()
                    .when(w < 760., |d| d.flex_col())
                    .child(body)
                    .child(panel);
            }
            Screen::Connect => {
                body = body
                    .items_center()
                    .when(t == Contemporary, |d| {
                        d.child(
                            photo!("ready")
                                .size(px((h * 0.4).min(w * 0.7)))
                                .rounded_full(),
                        )
                    })
                    .when(t == Vintage, |d| {
                        d.child(t.logo().w(px(w * 0.4)).h(px(w * 0.075)))
                            .child(Self::meter((w * 0.56).min(h * 1.25), 2))
                    })
                    .when(t == Millennium, |d| {
                        d.child(t.mark().size(px((w * 0.08).max(54.))))
                    })
                    .when(t != Vintage || !self.owned, |d| {
                        let name = if self.owned {
                            "Phonaris"
                        } else {
                            "Spotify Connect"
                        };
                        d.child(
                            t.heading(
                                name,
                                if t == Millennium { w * 0.52 } else { w * 0.8 },
                                w * 0.07,
                            )
                            .text_center(),
                        )
                    })
                    .child(t.hint().text_center().child(if self.owned {
                        format!(
                            "Open Spotify on the same network and choose {} in Devices.",
                            self.receiver_name.as_deref().unwrap_or("Phonaris")
                        )
                    } else {
                        "Choose your Soloist receiver in Spotify’s devices menu.".to_owned()
                    }))
                    .when(t == Millennium, |d| {
                        d.child(Self::segments(42).w(px(w * 0.46)).mt_3())
                    });
                actions = actions
                    .child(t.label("●  Ready to play").text_color(rgb(active)))
                    .child(button("Check connection", Action::Check, cx))
                    .when(self.owned, |d| {
                        d.child(button("Stop and change key", Action::ChangeKey, cx))
                    })
                    .child(self.button("⚙   Settings", Choice::Go(Settings), cx));
            }
            Screen::Unavailable => {
                body = body
                    .child(t.brand())
                    .child(heading("Check Spotify Soloist"))
                    .child(
                        t.hint()
                            .child("If Soloist is running, start it with --ws 127.0.0.1:0."),
                    );
                actions = actions
                    .child(button("Refresh", Action::Check, cx))
                    .child(button("Reconnect", Action::Start, cx));
            }
            Screen::Player(_) => unreachable!(),
        }
        let footer = row()
            .justify_between()
            .when(
                !matches!(self.screen, Screen::Checking | Screen::Connect),
                |d| d.child(self.button("←  Back", Choice::Back, cx)),
            )
            .child(actions)
            .when(t == Millennium && w >= 940., |d| d.child(t.brand()));
        self.deck(body, footer, w, h)
    }

    fn settings(
        &self,
        s: Option<&Playback>,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.theme;
        let style = t.style();
        let height = f32::from(window.viewport_size().height);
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
                    (Storage, "Storage", "Artwork cache".into()),
                    (About, "About", "Phonaris & Soloist".into()),
                ] {
                    if page == Connection && s.is_none() {
                        continue;
                    }
                    let focused = self.keyboard_focus && self.cursor == self.choices.borrow().len();
                    menu = menu.child(
                        self.target(Choice::Go(page), cx)
                            .justify_between()
                            .px_4()
                            .h(rems(3.05))
                            .border_b_1()
                            .when(!focused, |d| {
                                d.border_color(gpui::transparent_black()).child(
                                    div()
                                        .absolute()
                                        .bottom_0()
                                        .w_full()
                                        .h(px(1.))
                                        .bg(rgb(t.divider())),
                                )
                            })
                            .when(focused, |d| d.bg(rgb(t.selection())))
                            .child(text(19.).child(name))
                            .child(t.hint().child(format!("{value}    ›"))),
                    );
                }
                content = content.child(row().gap_10().child(menu).when(width >= 840., |d| {
                    d.child(
                        col()
                            .w(relative(0.39))
                            .gap_3()
                            .child(
                                t.device()
                                    .w_full()
                                    .h(px((width * 0.27).min(height * 0.52)))
                                    .object_fit(ObjectFit::Cover),
                            )
                            .child(
                                row()
                                    .justify_between()
                                    .child(text(20.).child(format!("{} Hi-Fi", self.theme.name())))
                                    .child(
                                        t.hint()
                                            .text_color(rgb(style.active))
                                            .child(self.theme.year()),
                                    ),
                            )
                            .child(t.hint().child("Saved on this device for all accounts.")),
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
                content=content.child(col().p_4().gap_1().bg(rgb(t.selection()))
                    .child(t.hint().child("Current stream"))
                    .child(text(28.).text_color(rgb(style.active)).child(stream_quality(s))))
                    .child(text(20.).child("Change quality in Spotify Connect"))
                    .child(t.hint().child(format!("1. Play a song in Spotify on your phone. Open Devices and select {receiver}.")))
                    .child(t.hint().child("2. Tap Change quality settings and choose an available level."))
                    .child(t.hint().child("This readout updates when Soloist reports a new stream quality."));
                "Audio"
            }
            Display => {
                let hint =
                    "Turn off TV mode to use compact layouts, the mini player and browser links.";
                content = content
                    .child(row().child(self.tv_checkbox(cx)))
                    .child(t.hint().child(hint))
                    .child(row().child(self.button(
                        if self.on_screen_keyboard {
                            "On-screen keyboard · On"
                        } else {
                            "On-screen keyboard · Off"
                        },
                        Choice::OnScreenKeyboard,
                        cx,
                    )))
                    .child(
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
                            .when(
                                !self.tv_mode && s.is_some() && !window.is_fullscreen(),
                                |d| d.child(self.button("Mini player", Choice::Compact, cx)),
                            ),
                    );
                "Display"
            }
            Library => {
                let library = &self.library;
                let demo = std::env::var_os("PHONARIS_DEMO").is_some();
                if library.linked {
                    content = content
                        .child(text(22.).child("Spotify library linked"))
                        .child(t.hint().child("Anyone using this receiver can browse these playlists. Unlink to remove playlist access from this device."));
                } else if !demo {
                    content = content
                        .child(t.hint().child("Soloist handles playback. To see your full library, create a Spotify Web API app and add this redirect URI."))
                        .child(text(20.).font_family(t.style().clock).text_color(rgb(style.active)).child("http://127.0.0.1:8888/callback"))
                        .child(t.hint().child("Paste the app’s Client ID here. Keep the client secret private. Approve access on this computer using the same account as Spotify Connect."));
                }
                let mut actions = row().gap_3().flex_wrap();
                if library.waiting {
                    actions = actions.child(self.button("Cancel sign-in", Choice::CancelLogin, cx));
                } else if library.busy.is_none() {
                    if library.linked {
                        actions = actions
                            .child(self.button("Refresh playlists", Choice::LoadPlaylists(0), cx))
                            .child(self.button("Unlink library", Choice::UnlinkLibrary, cx));
                    } else {
                        if !demo {
                            actions = actions.child(self.button(
                                "Paste client ID",
                                Choice::PasteClient,
                                cx,
                            ));
                        }
                        if demo || library.client.is_some() {
                            let label = if demo {
                                "Link demo library"
                            } else if self.tv_mode {
                                "Copy sign-in link"
                            } else {
                                "Sign in with Spotify"
                            };
                            actions = actions.child(self.primary(label, Choice::LinkLibrary, cx));
                        }
                        if !demo && !self.tv_mode {
                            actions = actions.child(self.button(
                                "Spotify Dashboard ↗",
                                Choice::Dashboard,
                                cx,
                            ));
                        }
                    }
                }
                content = content
                    .child(actions)
                    .when_some(library.message, |d, msg| d.child(t.hint().child(msg)));
                "Playlist library"
            }
            Connection => {
                content = content
                    .child(
                        text(22.)
                            .text_color(rgb(style.active))
                            .child("●   Spotify connected"),
                    )
                    .child(t.hint().child(if self.owned {
                        "Phonaris manages this Soloist receiver."
                    } else {
                        "An external Soloist receiver is running. Stop it before changing the key."
                    }))
                    .when_some(self.receiver_name.as_ref(), |d, name| {
                        d.child(t.hint().child(format!("Spotify Connect name · {name}")))
                    })
                    .child(
                        row()
                            .gap_3()
                            .flex_wrap()
                            .child(self.button("Playlist library", Choice::Go(Library), cx))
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
            Storage => {
                content = content
                    .child(text(22.).child("Artwork cache"))
                    .child(t.hint().child("Phonaris reuses covers for up to 24 hours and keeps up to 128 MB on disk."))
                    .child(row().child(self.button("Clear cache", Choice::ClearCache, cx)))
                    .child(t.hint().child(if self.clearing { "Clearing artwork…" } else {
                        self.cache_message.unwrap_or("Covers download again as needed. Your music and settings stay unchanged.")
                    }));
                "Storage"
            }
            About => {
                content=content.child(t.brand()).child(text(22.).child(concat!("Phonaris   ",env!("CARGO_PKG_VERSION"))))
                    .child(t.hint().child("A native Hi-Fi interface for Spotify Connect. Built with Rust and GPUI for Apple Silicon macOS and x86-64 Linux."))
                    .child(text(22.).mt_3().child("Spotify Soloist"))
                    .child(t.hint().child("Spotify’s local receiver handles sign-in, streaming and audio output. Phonaris sends playback commands over a local WebSocket. Soloist requires Spotify Premium."))
                    .when(!self.tv_mode, |d| d.child(row().child(self.button("Soloist documentation ↗",Choice::Docs,cx))));
                "About"
            }
            _ => unreachable!(),
        };
        let heading = t.heading(title, width * 0.82, (width * 0.043).clamp(28., 78.));
        let footer = row()
            .child(self.button("←  Back", Choice::Back, cx))
            .when(s.is_some(), |d| {
                d.child(self.button("Now playing", Choice::Go(Playing), cx))
            })
            .when(t != Contemporary && width > 660., |d| {
                d.child(div().flex_1()).child(t.brand())
            });
        self.deck(
            col()
                .gap_4()
                .when(self.page != Display || height >= 160., |d| d.child(heading))
                .child(content),
            footer,
            width,
            height,
        )
    }
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        let zoom = if self.page == Playing && self.queue_focus.is_none() {
            1.
        } else {
            (width / 1152.).min(height / 648.).max(1.)
        };
        window.set_rem_size(px(16. * zoom));
        self.retain_art(cx);
        self.choices.borrow_mut().clear();
        self.bar.update(cx, |bar, _| bar.visible = false);
        for view in [&self.title_scroll, &self.subtitle_scroll] {
            view.update(cx, |marquee, _| marquee.mounted = false);
        }
        let root = self
            .theme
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
            (Screen::Player(s), Playing) if widescreen(self.tv_mode, size) => {
                self.receiver(s, width, height, cx)
            }
            (Screen::Player(s), Playing) => self
                .theme
                .base()
                .size_full()
                .child(self.playback(s, window, cx)),
            (_, Welcome) => self.welcome(width, height, cx),
            (Screen::Player(_), Playlist) => self.playlist_page(width, height, cx),
            _ => {
                let content = match (&self.screen, self.page) {
                    (_, Appearance) => self.appearance(width, height, cx),
                    (Screen::Player(s), Home) => self.home(s, width, height, cx),
                    (Screen::Player(s), _) => self.settings(Some(s), width, window, cx),
                    (Screen::Connect, Settings | About | Audio | Display | Storage) => {
                        self.settings(None, width, window, cx)
                    }
                    _ => self.setup(width, height, cx),
                };
                div().size_full().child(
                    col()
                        .id("surface")
                        .track_scroll(&self.scroll)
                        .size_full()
                        .overflow_y_scroll()
                        .when(self.page == Home, |d| d.restrict_scroll_to_axis())
                        .child(content),
                )
            }
        };
        for view in [&self.title_scroll, &self.subtitle_scroll] {
            view.update(cx, |marquee, _| {
                if !marquee.mounted {
                    marquee.hide();
                }
            });
        }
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
fn desktop_layouts_require_tv_mode_to_be_off() {
    for viewport in [size(px(360.), px(80.)), size(px(704.), px(264.))] {
        assert!(widescreen(true, viewport));
        assert!(!widescreen(false, viewport));
    }
    assert!(widescreen(false, size(px(840.), px(475.))));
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
