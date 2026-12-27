use super::*;
use display::display_title;
use gpui::{
    AnimationExt, Div, FontWeight, ObjectFit, SpringAnimation, SpringConfig, Stateful, StyledImage,
    relative, rems,
};
use scrollbar::{PageScroll, scrollbar};
use theme::{Theme::*, artwork, photo};

mod settings;
use settings::SettingsPage;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Welcome,
    ChooseTheme,
    Setup,
    Playing,
    Home,
    Settings(SettingsPage),
    Library,
    Playlist,
}

impl Page {
    pub const SETTINGS: Self = Self::Settings(SettingsPage::Appearance);
}

pub struct PlayingReturn {
    page: Page,
    cursor: usize,
    scroll: gpui::Point<gpui::Pixels>,
    keyboard_focus: bool,
    settings_return: Page,
    home_focus: Option<HomeFocus>,
}

pub enum HomeFocus {
    Footer(usize),
    Recent(soloist::SpotifyUri),
}

use Page::*;
#[derive(Clone)]
pub enum Choice {
    Go(Page),
    AskExit,
    Back,
    Theme(Theme),
    SettingsSection(SettingsPage),
    Request(Action),
    Queue,
    Dim,
    Play(Control),
    OpenPlaylist(usize),
    OpenLikedSongs,
    ScrollPlaylists { left: bool },
    PlayLikedSongs,
    ShufflePlaylist,
    RetryPlaylist,
    PlaylistSearch(playlist::SearchAction),
    EditDeviceName,
    SaveDeviceName,
    CancelDeviceName,
    PasteClient,
    LinkLibrary,
    UnlinkLibrary,
    CancelLogin,
    LoadPlaylists(usize),
    ClearCache,
    OnScreenKeyboard,
    Fullscreen,
}
fn selects(key: &str) -> bool {
    matches!(key, "enter" | "return" | "select")
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ExitChoice {
    Cancel,
    Exit,
}

impl ExitChoice {
    fn key(self, key: &str) -> Option<Self> {
        match key {
            "escape" | "backspace" | "browserback" => None,
            "left" | "up" => Some(Self::Cancel),
            "right" | "down" => Some(Self::Exit),
            "tab" if self == Self::Cancel => Some(Self::Exit),
            "tab" => Some(Self::Cancel),
            _ => Some(self),
        }
    }
}

impl HomeFocus {
    fn footer(choices: &[(Choice, gpui::ScrollAnchor)]) -> Option<usize> {
        choices
            .iter()
            .position(|(choice, _)| matches!(choice, Choice::Go(Playing)))
    }

    fn capture(choices: &[(Choice, gpui::ScrollAnchor)], cursor: usize) -> Option<Self> {
        if let (Choice::Play(Control::QueueItem(uri)), _) = choices.get(cursor)? {
            return Some(Self::Recent(uri.clone()));
        }
        cursor.checked_sub(Self::footer(choices)?).map(Self::Footer)
    }

    fn restore(&self, choices: &[(Choice, gpui::ScrollAnchor)]) -> Option<usize> {
        let footer = Self::footer(choices)?;
        match self {
            Self::Footer(offset) => footer.checked_add(*offset).filter(|index| *index < choices.len()),
            Self::Recent(uri) => Some(
                choices
                    .iter()
                    .position(|(choice, _)| {
                        matches!(choice, Choice::Play(Control::QueueItem(item)) if item == uri)
                    })
                    .unwrap_or(footer),
            ),
        }
    }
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
    pub fn settings_icon(self, size: f32) -> gpui::Svg {
        gpui::svg()
            .data(include_bytes!("../assets/settings.svg"))
            .size(px(size))
            .text_color(rgb(self.style().text))
    }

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
        self.receiver_name_edit = None;
        self.home_return_focus = None;
        if matches!(page, Settings(_)) && !matches!(self.page, Settings(_)) {
            self.settings_return = match self.page {
                Setup => Setup,
                Home | Playlist => Home,
                _ => Playing,
            };
        }
        if page == Playing {
            if self.page != Playing
                && !(matches!(self.page, Settings(_)) && self.settings_return == Playing)
            {
                self.playing_return = matches!(self.page, Home | Playlist | Library | Settings(_))
                    .then(|| PlayingReturn {
                        page: self.page,
                        cursor: self.cursor,
                        scroll: self.scroll.offset(),
                        keyboard_focus: self.keyboard_focus,
                        settings_return: self.settings_return,
                        home_focus: if self.page == Home {
                            HomeFocus::capture(&self.choices.borrow(), self.cursor)
                        } else {
                            None
                        },
                    });
            }
        } else if !matches!(page, Settings(_)) || self.settings_return != Playing {
            self.playing_return = None;
        }
        if page != Playlist
            && self
                .playing_return
                .as_ref()
                .is_none_or(|previous| previous.page != Playlist)
        {
            self.playlist_view = None;
        }
        if self.page == Playlist && page != Playlist && self.playlist_playback.take().is_some() {
            self.progress = None;
        }
        self.scroll.set_offset(Default::default());
        self.page = page;
        self.cache_message = None;
        self.queue_focus = None;
        self.cursor = if page == Playing {
            2
        } else if page == ChooseTheme {
            Theme::ALL
                .iter()
                .position(|t| *t == self.theme)
                .unwrap_or_default()
        } else {
            0
        };
        self.message = None;
    }

    fn back_from_playing(&mut self) {
        let Some(previous) = self
            .playing_return
            .take()
            .filter(|previous| previous.page != Playlist || self.playlist_view.is_some())
        else {
            self.navigate(Home);
            return;
        };
        self.navigate(previous.page);
        self.cursor = previous.cursor;
        self.scroll.set_offset(previous.scroll);
        self.keyboard_focus = previous.keyboard_focus;
        self.settings_return = previous.settings_return;
        self.home_return_focus = previous.home_focus;
    }

    fn choose(&mut self, item: Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.last_input = std::time::Instant::now();
        if !matches!(item, Choice::Back | Choice::Queue | Choice::Play(_)) {
            self.motion.press(self.cursor);
        }
        match item {
            Choice::Back => {
                if self.page == Playlist {
                    self.close_playlist();
                } else if let Settings(section) = self.page {
                    self.back_from_settings(section);
                } else if self.queue_focus.take().is_none() {
                    if self.page == Playing {
                        self.back_from_playing();
                    } else {
                        self.navigate(match self.page {
                            Setup if matches!(self.screen, Screen::Connect | Screen::Checking) => {
                                Setup
                            }
                            Setup => ChooseTheme,
                            ChooseTheme => Welcome,
                            Library => Home,
                            Welcome => Welcome,
                            _ => Playing,
                        });
                    }
                }
            }
            Choice::Go(page) => self.navigate(page),
            Choice::AskExit => self.exit_prompt = Some(ExitChoice::Cancel),
            Choice::SettingsSection(section) => self.open_settings_section(section),
            Choice::Theme(t) => {
                self.theme = t;
                self.preference_error = t.save().is_err();
                if self.page == ChooseTheme {
                    self.navigate(Setup);
                }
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
            Choice::ScrollPlaylists { left } => self.scroll_playlist_shelf(left),
            Choice::PlayLikedSongs => self.play_liked_songs(cx),
            Choice::ShufflePlaylist => self.shuffle_playlist(cx),
            Choice::RetryPlaylist => self.load_playlist(cx),
            Choice::PlaylistSearch(action) => self.update_playlist_search(action),
            Choice::EditDeviceName => self.edit_device_name(),
            Choice::SaveDeviceName => self.save_device_name(cx),
            Choice::CancelDeviceName => self.cancel_device_name(),
            Choice::Queue => {
                if let Screen::Player(s) = &self.screen {
                    self.show_queue(s.index, cx);
                }
            }
            Choice::Dim => self.dim = !self.dim,
            Choice::PasteClient => self.library.paste(cx),
            Choice::LinkLibrary => {
                self.playlist_scroll.set_offset(Default::default());
                self.library.connect(cx);
            }
            Choice::UnlinkLibrary => self.library.unlink(cx),
            Choice::CancelLogin => self.library.cancel(),
            Choice::LoadPlaylists(offset) => {
                if offset == 0 {
                    self.playlist_scroll.set_offset(Default::default());
                    if self.library.busy.is_none() {
                        self.library.liked_songs.refresh();
                    }
                }
                self.library.fetch(offset, None, cx);
            }
            Choice::ClearCache => self.clear_cache(cx),
            Choice::OnScreenKeyboard => {
                self.on_screen_keyboard = !self.on_screen_keyboard;
                self.preference_error =
                    preferences::save_on_screen_keyboard(self.on_screen_keyboard).is_err();
            }
            Choice::Fullscreen => window.toggle_fullscreen(),
        }
        cx.notify();
    }

    pub fn target(&self, item: Choice, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut choices = self.choices.borrow_mut();
        let id = choices.len();
        let anchor = gpui::ScrollAnchor::for_handle(self.scroll.clone());
        choices.push((item.clone(), anchor.clone()));
        let active = match (&item, self.theme) {
            (Choice::Play(_) | Choice::PlayLikedSongs, _) if self.page == Playlist => {
                self.theme.style().text
            }
            (Choice::Request(Action::Control(Control::Pause | Control::Play)), Contemporary) => {
                0xffffff
            }
            _ => self.theme.style().active,
        };
        let focus = self.motion.highlight(Focus::Control(id));
        let shelf = matches!(item, Choice::OpenPlaylist(_) | Choice::OpenLikedSongs);
        let depth = self.motion.depth(id);
        row()
            .id(("choice", id))
            .anchor_scroll(Some(anchor))
            .justify_center()
            .min_h(px(40.))
            .min_w(px(40.))
            .rounded_sm()
            .border_2()
            .border_color(rgb(active).opacity(focus))
            .when(shelf && focus > 0., |d| d.relative().top(px(-3. * focus)))
            .when(depth > 0., |d| {
                d.relative().top(px(depth * 2.)).opacity(1. - 0.18 * depth)
            })
            .active(|d| d.opacity(0.7))
            .cursor_pointer()
            .hover(|d| d.opacity(0.82))
            .on_click(cx.listener(move |p, _, w, cx| {
                if p.page == Playlist
                    && let Some(view) = &mut p.playlist_view
                {
                    view.focused_track = None;
                }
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
    fn answer_exit(&mut self, choice: ExitChoice, cx: &mut Context<Self>) {
        self.exit_prompt = None;
        if choice == ExitChoice::Exit {
            cx.quit();
        } else {
            cx.notify();
        }
    }

    fn exit_dialog(&self, selected: ExitChoice, cx: &mut Context<Self>) -> Div {
        let style = self.theme.style();
        let button = |label: &'static str, choice| {
            row()
                .id(label)
                .justify_center()
                .min_w_24()
                .min_h_10()
                .px_4()
                .cursor_pointer()
                .rounded_sm()
                .border_2()
                .border_color(rgb(if selected == choice {
                    style.active
                } else {
                    self.theme.divider()
                }))
                .hover(|d| d.bg(rgb(style.active).opacity(0.14)))
                .on_click(cx.listener(move |p, _, _, cx| p.answer_exit(choice, cx)))
                .child(self.theme.label(label))
        };
        row()
            .absolute()
            .inset_0()
            .occlude()
            .justify_center()
            .bg(gpui::rgba(0x00000099))
            .child(
                col()
                    .items_center()
                    .p_6()
                    .gap_5()
                    .rounded_md()
                    .shadow_xl()
                    .border_1()
                    .border_color(rgb(self.theme.divider()))
                    .bg(rgb(style.surface))
                    .child(text(19.).font_family(style.title).child("Exit Phonaris?"))
                    .child(
                        row()
                            .gap_3()
                            .child(button("Cancel", ExitChoice::Cancel))
                            .child(button("Exit", ExitChoice::Exit)),
                    ),
            )
    }

    fn dimmed(&self) -> bool {
        self.dim && self.last_input.elapsed().as_secs() >= 600
    }

    fn wake(&mut self, cx: &mut Context<Self>) {
        if self.dimmed() {
            cx.notify();
        }
        self.last_input = std::time::Instant::now();
    }

    fn handle_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.last_input = std::time::Instant::now();
        cx.notify();
        let k = &e.keystroke;
        let key = k.key.as_str();
        if let Some(choice) = self.exit_prompt {
            if !e.is_held {
                if selects(key) {
                    self.answer_exit(choice, cx);
                } else {
                    self.exit_prompt = choice.key(key);
                }
            }
            return;
        }
        if key == "escape" && self.page == Home {
            if !e.is_held {
                self.choose(Choice::AskExit, w, cx);
            }
            return;
        }
        if let Some(event) = media::keyboard_event(key) {
            if !e.is_held {
                self.media_control(event, cx);
            }
            return;
        }
        if self.handle_device_name_key(e, cx) {
            return;
        }
        if self.page == Playlist && self.handle_playlist_search_key(k, w) {
            return;
        }
        if selects(key)
            || matches!(
                key,
                "tab"
                    | "up"
                    | "down"
                    | "left"
                    | "right"
                    | "q"
                    | "s"
                    | "h"
                    | "t"
                    | "home"
                    | "end"
                    | "pageup"
                    | "pagedown"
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
        if e.is_held && selects(key) && (self.page == Playlist || self.queue_focus.is_some()) {
            return;
        }
        if self.page == Playlist && self.handle_playlist_key(key, w, cx) {
            return;
        }
        if let Some(scroll) = PageScroll::from_key(key) {
            if let Some(focus) = self.queue_focus
                && let Screen::Player(state) = &self.screen
            {
                let viewport = self
                    .queue_scroll
                    .0
                    .borrow()
                    .base_handle
                    .bounds()
                    .size
                    .height;
                let rows = ((viewport / (w.rem_size() * 3.)) as usize).max(1);
                let focus = if self.motion.keyboard_scrolling() {
                    focus
                } else {
                    self.visible_queue_row(focus, state.queue.len(), w)
                };
                self.focus_queue(scroll.index(focus, rows, state.queue.len()), w);
            } else if !matches!(self.page, Playing | Playlist | Welcome) {
                scroll.apply(&self.scroll);
            }
            return;
        }
        if let Settings(section) = self.page
            && self.handle_settings_key(section, e, w, cx)
        {
            return;
        }
        if let Screen::Player(s) = &self.screen {
            match key {
                "space" => {
                    if let Some(id) = self.choices.borrow().iter().position(|(choice, _)| {
                        matches!(
                            choice,
                            Choice::Request(Action::Control(Control::Pause | Control::Play))
                        )
                    }) {
                        self.motion.press(id);
                    }
                    return self.request(Action::Control(Self::toggle(s)), cx);
                }
                "r" => return self.request(Action::Check, cx),
                "s" => return self.navigate(Page::SETTINGS),
                "h" if self.page == Playlist => return self.close_playlist(),
                "h" => return self.navigate(Home),
                "t" => return self.navigate(Page::SETTINGS),
                "q" => {
                    let index = s.index;
                    if self.page != Playing {
                        self.navigate(Playing);
                    }
                    return self.show_queue(index, cx);
                }
                "up" | "down" if self.queue_focus.is_some() => {
                    let focus = self.queue_focus.unwrap_or_default();
                    let i = if self.motion.keyboard_scrolling() {
                        focus
                    } else {
                        self.visible_queue_row(focus, s.queue.len(), w)
                    };
                    let next = if key == "up" {
                        i.saturating_sub(1)
                    } else {
                        (i + 1).min(s.queue.len())
                    };
                    self.focus_queue(next, w);
                    return;
                }
                key if selects(key) && self.queue_focus.is_some() => {
                    let focus = self.queue_focus.unwrap_or_default();
                    let visible = self.visible_queue_row(focus, s.queue.len(), w);
                    if visible != focus {
                        if !self.motion.keyboard_scrolling() {
                            self.queue_focus = Some(visible);
                        }
                        return;
                    }
                    let control = s.tracks().nth(focus).and_then(Track::play);
                    if let Some(control) = control {
                        self.choose(Choice::Play(control), w, cx);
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
        if !matches!(self.page, Playing | Playlist) {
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
                        self.primary("Get Started", Choice::Go(ChooseTheme), cx)
                            .w(px((w * 0.18).max(145.)))
                            .min_h(px(h * 0.085)),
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

    fn choose_theme(&self, w: f32, h: f32, cx: &mut Context<Self>) -> Div {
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
                            "Scan the code with your phone to open the Soloist dashboard.",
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
                            self.receiver_name
                                .as_ref()
                                .map_or("Phonaris", preferences::ReceiverName::advertised)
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
                    .child(self.button("Settings", Choice::Go(Page::SETTINGS), cx));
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
        let focus = self.keyboard_focus.then(|| {
            if let Some(index) = self.queue_focus {
                Focus::Queue(index)
            } else if self.page == Playlist
                && let Some(index) = self.playlist_view.as_ref().and_then(|v| v.focused_track)
            {
                Focus::Track(index)
            } else {
                Focus::Control(self.cursor)
            }
        });
        self.motion
            .route(self.page, self.queue_focus.is_some(), &self.screen);
        self.motion.update(focus, window, cx);
        self.retain_art(cx);
        let album = match (&self.screen, self.page) {
            (Screen::Player(state), Playing) if self.window_visible && !cx.reduce_motion() => {
                state.track.cover.as_ref()
            }
            _ => None,
        };
        self.motion.album(album, &self.covers);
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
                p.wake(cx);
                if p.keyboard_focus {
                    p.keyboard_focus = false;
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(Self::handle_key))
            .on_scroll(cx.listener(|p, _, _, cx| p.wake(cx)))
            .on_mouse_move(cx.listener(|p, _, _, cx| p.wake(cx)));
        let body = match (&self.screen, self.page) {
            (Screen::Player(s), Playing) => self.receiver(s, width, height, cx),
            (_, Welcome) => self.welcome(width, height, cx),
            (Screen::Player(_) | Screen::Connect, Settings(section)) => {
                self.settings(section, window, cx)
            }
            (Screen::Player(_), Playlist) => self.playlist_page(width, height, cx),
            _ => {
                let content = match (&self.screen, self.page) {
                    (_, ChooseTheme) => self.choose_theme(width, height, cx),
                    (Screen::Player(s), Home) => self.home(s, width, height, cx),
                    (Screen::Player(_), Library) => self.library_page(width, height, cx),
                    _ => self.setup(width, height, cx),
                };
                div()
                    .relative()
                    .size_full()
                    .child(
                        col()
                            .id("surface")
                            .track_scroll(&self.scroll)
                            .size_full()
                            .overflow_y_scroll()
                            .when(self.page == Home, |d| d.restrict_scroll_to_axis())
                            .child(content),
                    )
                    .child(scrollbar(
                        "page-scrollbar",
                        &self.scroll,
                        rgb(self.theme.style().text),
                    ))
            }
        };
        for view in [&self.title_scroll, &self.subtitle_scroll] {
            view.update(cx, |marquee, _| {
                if !marquee.mounted {
                    marquee.hide();
                }
            });
        }
        if let Some(focus) = self.home_return_focus.take()
            && let Some(index) = focus.restore(&self.choices.borrow())
            && self.cursor != index
        {
            self.cursor = index;
            cx.notify();
        }
        if self.cursor >= self.choices.borrow().len() {
            self.cursor = if let Settings(section) = self.page {
                self.settings_category_index(section)
            } else {
                0
            };
        }
        let dimmed = self.dimmed();
        let offset = self.motion.offset;
        root.overflow_hidden()
            .child(
                body.when(!self.motion.details_only && offset != 0., |body| {
                    body.relative()
                        .top(px(12. * offset))
                        .opacity(1. - 0.55 * offset.abs())
                }),
            )
            .when_some(self.exit_prompt, |root, selected| {
                root.child(self.exit_dialog(selected, cx))
            })
            .child(
                div().absolute().inset_0().with_spring(
                    "idle-dimmer",
                    SpringAnimation::new(if dimmed {
                        SpringConfig::new(100., 20., 1.)
                    } else {
                        SpringConfig::new(1600., 80., 1.)
                    })
                    .to(dimmed),
                    |overlay, phase| overlay.bg(gpui::rgba(0x000000b0).opacity(phase.0)),
                ),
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

#[test]
fn returning_home_follows_the_footer_and_surviving_recent_tracks() {
    let anchor = gpui::ScrollAnchor::for_handle(Default::default());
    let track = |id| {
        Choice::Play(Control::QueueItem(
            soloist::SpotifyUri::try_new(format!("spotify:track:{id}")).expect("demo track"),
        ))
    };
    let original = [
        (track("Orbit"), anchor.clone()),
        (Choice::Go(Playing), anchor.clone()),
    ];
    let recent = HomeFocus::capture(&original, 0).expect("recent choice");
    let footer = HomeFocus::capture(&original, 1).expect("footer choice");
    let reordered = [
        (track("Daybreak"), anchor.clone()),
        original[0].clone(),
        original[1].clone(),
    ];
    assert_eq!(recent.restore(&reordered), Some(1));
    assert_eq!(footer.restore(&reordered), Some(2));
    assert_eq!(recent.restore(&[(Choice::Go(Playing), anchor)]), Some(0));
}

#[test]
fn exit_prompt_keeps_shortcuts_modal_and_escape_cancels() {
    use ExitChoice::*;
    assert_eq!(Cancel.key("s"), Some(Cancel));
    assert_eq!(Cancel.key("right"), Some(Exit));
    assert_eq!(Exit.key("tab"), Some(Cancel));
    assert_eq!(Exit.key("escape"), None);
}
