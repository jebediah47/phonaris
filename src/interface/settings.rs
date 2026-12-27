use super::*;
use soloist::{Quality, Volume};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    Appearance,
    Audio,
    Display,
    Connection,
    Storage,
    About,
    Library,
}

use SettingsPage::{About, Appearance, Audio, Connection, Display, Storage};

impl SettingsPage {
    fn label(self) -> &'static str {
        match self {
            Appearance => "Appearance",
            Audio => "Audio",
            Display => "Display",
            Connection => "Connection",
            Storage => "Storage",
            About => "About",
            Self::Library => "Playlist library",
        }
    }

    fn category(self) -> Self {
        if self == Self::Library {
            Connection
        } else {
            self
        }
    }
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

fn append_device_name(draft: &mut String, input: &str) {
    let remaining = preferences::DEVICE_NAME_LIMIT.saturating_sub(draft.chars().count());
    draft.extend(input.chars().filter(|c| !c.is_control()).take(remaining));
}

impl Player {
    fn settings_categories(&self) -> impl Iterator<Item = SettingsPage> {
        let connected = matches!(self.screen, Screen::Player(_)) || self.owned;
        [Appearance, Audio, Display, Connection, Storage, About]
            .into_iter()
            .filter(move |page| connected || *page != Connection)
    }

    pub(super) fn settings_category_index(&self, section: SettingsPage) -> usize {
        self.settings_categories()
            .position(|page| page == section.category())
            .unwrap_or_default()
    }

    pub(super) fn open_settings_section(&mut self, section: SettingsPage) {
        if self.page != Settings(section) {
            self.navigate(Settings(section));
        }
        self.scroll.set_offset(Default::default());
        self.cursor = self.settings_categories().count() + 1;
    }

    pub(super) fn back_from_settings(&mut self, section: SettingsPage) {
        if section == SettingsPage::Library {
            self.navigate(Settings(Connection));
            self.cursor = self.settings_category_index(Connection);
        } else if self.cursor > self.settings_categories().count() {
            self.cursor = self.settings_category_index(section);
        } else {
            self.navigate(self.settings_return);
        }
    }

    pub(super) fn handle_settings_key(
        &mut self,
        section: SettingsPage,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        let menu_count = self.settings_categories().count() + 1;
        let count = self.choices.borrow().len();
        if count == 0 {
            return false;
        }
        let in_menu = self.cursor < menu_count;
        let range = match key {
            "left" => {
                if !in_menu {
                    self.cursor = self.settings_category_index(section);
                }
                return true;
            }
            key if matches!(key, "right" | "space") || selects(key) => {
                let choice = self.choices.borrow().get(self.cursor).cloned();
                if let Some((choice, _)) = choice
                    && !event.is_held
                    && (key != "right" || matches!(choice, Choice::SettingsSection(_)) && in_menu)
                {
                    self.choose(choice, window, cx);
                }
                return true;
            }
            "up" | "down" if in_menu => 0..menu_count,
            "up" | "down" => menu_count..count,
            "tab" => 0..count,
            _ => return false,
        };
        let backwards = key == "up" || key == "tab" && event.keystroke.modifiers.shift;
        self.cursor = if backwards {
            self.cursor
                .checked_sub(1)
                .filter(|&index| range.contains(&index))
                .unwrap_or(range.end - 1)
        } else if range.contains(&(self.cursor + 1)) {
            self.cursor + 1
        } else {
            range.start
        };
        let focused = self.choices.borrow().get(self.cursor).cloned();
        match focused {
            Some((Choice::SettingsSection(page), _))
                if self.cursor < menu_count && page != section && page != section.category() =>
            {
                self.navigate(Settings(page));
                self.cursor = self.settings_category_index(page);
            }
            Some((_, anchor)) if self.cursor >= menu_count => anchor.scroll_to(window, cx),
            _ => {}
        }
        true
    }

    pub(super) fn settings(
        &self,
        section: SettingsPage,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.theme;
        let style = t.style();
        let menu = col()
            .w(relative(0.27))
            .flex_shrink_0()
            .gap_1()
            .children(self.settings_categories().map(|page| {
                let active = page == section.category();
                self.target(Choice::SettingsSection(page), cx)
                    .justify_start()
                    .gap_3()
                    .px_3()
                    .min_h(rems(2.7))
                    .when(active, |d| d.bg(rgb(t.selection())))
                    .child(
                        div()
                            .h(rems(1.15))
                            .w(px(3.))
                            .rounded_full()
                            .when(active, |d| d.bg(rgb(style.active))),
                    )
                    .child(text(18.).child(page.label()))
            }))
            .child(
                div()
                    .mt_2()
                    .child(self.button("← Back", Choice::Go(self.settings_return), cx)),
            );
        let state = match &self.screen {
            Screen::Player(state) => Some(state.as_ref()),
            _ => None,
        };
        let details = match section {
            Appearance => self.appearance_settings(cx),
            Audio => self.audio_settings(state, cx),
            Display => self.display_settings(window, cx),
            Connection => self.connection_settings(cx),
            Storage => self.storage_settings(cx),
            About => self.about_settings(),
            SettingsPage::Library => self.library_settings(cx),
        };
        col()
            .size_full()
            .px(rems(2.5))
            .pt(rems(1.5))
            .pb(rems(1.))
            .gap_4()
            .child(
                row()
                    .justify_between()
                    .border_b_1()
                    .border_color(rgb(t.divider()))
                    .pb_2()
                    .child(text(34.).font_weight(FontWeight::MEDIUM).child("Settings"))
                    .child(t.brand()),
            )
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .gap_6()
                    .child(menu)
                    .child(
                        div()
                            .relative()
                            .when(self.motion.details_only, |pane| {
                                let offset = self.motion.offset.abs();
                                pane.left(px(10. * offset)).opacity(1. - 0.55 * offset)
                            })
                            .h_full()
                            .flex_1()
                            .min_w_0()
                            .child(
                                col()
                                    .id("settings-details")
                                    .track_scroll(&self.scroll)
                                    .overflow_y_scroll()
                                    .size_full()
                                    .border_l_1()
                                    .border_color(rgb(t.divider()))
                                    .pl_6()
                                    .pr_3()
                                    .gap_2()
                                    .child(
                                        text(25.)
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(section.label()),
                                    )
                                    .child(details)
                                    .when(self.preference_error, |d| {
                                        d.child(t.hint().child("Settings could not be saved."))
                                    })
                                    .when_some(self.message.clone(), |d, message| {
                                        d.child(
                                            t.hint().text_color(rgb(style.active)).child(message),
                                        )
                                    }),
                            )
                            .child(scrollbar(
                                "settings-scrollbar",
                                &self.scroll,
                                rgb(style.text),
                            )),
                    ),
            )
    }

    fn setting_row(
        &self,
        label: &'static str,
        description: Option<&'static str>,
        control: impl IntoElement,
    ) -> Div {
        row()
            .w_full()
            .min_h(rems(3.5))
            .gap_4()
            .p_2()
            .justify_between()
            .border_b_1()
            .border_color(rgb(self.theme.divider()))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(text(18.).child(label))
                    .when_some(description, |d, info| {
                        d.child(self.theme.hint().child(info))
                    }),
            )
            .child(row().flex_shrink_0().child(control))
    }

    fn appearance_settings(&self, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let style = t.style();
        col()
            .gap_1()
            .child(t.hint().child("Choose the hi-fi design for this receiver."))
            .children(Theme::ALL.map(|theme| {
                let active = t == theme;
                let preview = row()
                    .gap_3()
                    .child(
                        theme
                            .preview()
                            .w(rems(4.5))
                            .h(rems(2.5))
                            .object_fit(ObjectFit::Cover)
                            .rounded_sm(),
                    )
                    .child(
                        t.hint()
                            .w(rems(4.))
                            .text_right()
                            .when(active, |d| d.text_color(rgb(style.active)))
                            .child(if active { "Active" } else { theme.year() }),
                    );
                self.target(Choice::Theme(theme), cx)
                    .when(active, |d| d.bg(rgb(t.selection())))
                    .child(self.setting_row(theme.name(), None, preview))
            }))
    }

    fn toggle_setting(
        &self,
        label: &'static str,
        description: &'static str,
        enabled: bool,
        choice: Choice,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = self.theme;
        let indicator = row()
            .gap_2()
            .child(t.hint().child(if enabled { "On" } else { "Off" }))
            .child(
                row()
                    .w(rems(2.5))
                    .h(rems(1.4))
                    .px_1()
                    .rounded_full()
                    .bg(rgb(if enabled {
                        t.style().active
                    } else {
                        t.divider()
                    }))
                    .child(
                        div()
                            .size(rems(0.86))
                            .rounded_full()
                            .bg(rgb(t.style().surface))
                            .relative()
                            .with_spring(
                                "thumb",
                                SpringAnimation::new(SpringConfig::new(1024., 64., 1.)).to(enabled),
                                |thumb, phase| thumb.left(rems(phase.interpolate(0., 1.14))),
                            ),
                    ),
            );
        self.target(choice, cx)
            .child(self.setting_row(label, Some(description), indicator))
    }

    fn display_settings(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        col()
            .gap_1()
            .child(self.toggle_setting(
                "On-screen keyboard",
                "Enter playlist searches with a remote.",
                self.on_screen_keyboard,
                Choice::OnScreenKeyboard,
                cx,
            ))
            .child(self.toggle_setting(
                "Full screen",
                "Fill the TV with Phonaris.",
                window.is_fullscreen(),
                Choice::Fullscreen,
                cx,
            ))
            .child(self.toggle_setting(
                "Dim after 10 minutes",
                "Dim the display after 10 minutes without input.",
                self.dim,
                Choice::Dim,
                cx,
            ))
    }

    fn audio_settings(&self, state: Option<&Playback>, cx: &mut Context<Self>) -> Div {
        let mut content = col().gap_1();
        if let Some(volume) = state.and_then(|s| s.volume) {
            let adjust = |delta: i16| {
                let level = (i16::from(volume.into_inner()) + delta).clamp(0, 100);
                let volume = Volume::try_new(level as u8).expect("clamped volume");
                Choice::Request(Action::Control(Control::SetVolume(volume)))
            };
            content = content.child(
                self.setting_row(
                    "Output volume",
                    None,
                    row()
                        .gap_2()
                        .child(self.button("−", adjust(-5), cx))
                        .child(
                            text(18.)
                                .w(rems(3.25))
                                .text_center()
                                .child(format!("{volume}%")),
                        )
                        .child(self.button("+", adjust(5), cx)),
                ),
            );
        }
        content.child(self.setting_row(
            "Current stream",
            Some("Choose Change quality settings in Spotify’s Devices menu."),
            self.theme.hint().child(stream_quality(state)),
        ))
    }

    fn connection_settings(&self, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        col()
            .gap_1()
            .child(self.setting_row(
                "Spotify Connect",
                Some(if self.owned {
                    "Phonaris manages this Soloist receiver."
                } else {
                    "An external Soloist receiver is running."
                }),
                t.hint().child(if matches!(self.screen, Screen::Player(_)) {
                    "Connected"
                } else {
                    "Waiting for Spotify"
                }),
            ))
            .when_some(self.receiver_name.as_ref(), |d, name| {
                let active = match &self.screen {
                    Screen::Player(state) => name.active(state.active_device.as_deref()),
                    _ => None,
                };
                let displayed = active.unwrap_or(if self.owned {
                    name.advertised()
                } else {
                    &name.legacy
                });
                d.child(self.device_name_settings(displayed, cx))
            })
            .child(self.setting_row(
                "Playlist library",
                Some("Manage access to saved playlists and Liked Songs."),
                self.button("Manage", Choice::SettingsSection(SettingsPage::Library), cx),
            ))
            .child(self.setting_row(
                "Connection status",
                None,
                self.button("Refresh", Choice::Request(Action::Check), cx),
            ))
            .when(self.owned, |d| {
                d.child(self.setting_row(
                    "Soloist key",
                    Some("Stop this receiver to enter a replacement key."),
                    self.button("Change key", Choice::Request(Action::ChangeKey), cx),
                ))
            })
    }

    fn device_name_settings(&self, name: &str, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        if let Some(draft) = &self.receiver_name_edit {
            return col()
                .p_2()
                .gap_2()
                .border_b_1()
                .border_color(rgb(t.divider()))
                .child(text(18.).child("Device name"))
                .child(
                    text(18.)
                        .px_3()
                        .py_2()
                        .bg(rgb(t.selection()))
                        .whitespace_normal()
                        .child(format!("{draft}▏")),
                )
                .child(t.hint().child("Saving restarts the Spotify receiver."))
                .child(
                    row()
                        .gap_2()
                        .child(self.button("Save", Choice::SaveDeviceName, cx))
                        .child(self.button("Cancel", Choice::CancelDeviceName, cx)),
                );
        }
        self.setting_row(
            "Device name",
            None,
            row()
                .min_w_0()
                .gap_2()
                .child(t.hint().truncate().child(name.to_owned()))
                .when(self.owned, |d| {
                    d.child(
                        self.button("Rename", Choice::EditDeviceName, cx)
                            .flex_none(),
                    )
                }),
        )
    }

    pub(super) fn edit_device_name(&mut self) {
        if self.owned && self.progress.is_none() {
            self.receiver_name_edit = self
                .receiver_name
                .as_ref()
                .map(|n| n.advertised().to_owned());
            self.preference_error = false;
            self.message = None;
        }
    }

    pub(super) fn cancel_device_name(&mut self) {
        self.receiver_name_edit = None;
        self.preference_error = false;
        self.message = None;
    }

    pub(super) fn save_device_name(&mut self, cx: &mut Context<Self>) {
        if !self.owned || self.progress.is_some() {
            return;
        }
        let (Some(draft), Some(name)) = (&self.receiver_name_edit, &mut self.receiver_name) else {
            return;
        };
        if draft.trim() == name.advertised() {
            self.cancel_device_name();
            return;
        }
        match name.save_custom(draft) {
            Ok(()) => {
                let name = name.advertised().to_owned();
                self.cancel_device_name();
                self.request(Action::Rename(name), cx);
            }
            Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {
                self.message = Some("Enter a device name of 1–64 characters.".into());
            }
            Err(_) => self.preference_error = true,
        }
    }

    pub(super) fn handle_device_name_key(
        &mut self,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(draft) = &mut self.receiver_name_edit else {
            return false;
        };
        let key = &event.keystroke;
        let command = key.modifiers.control || key.modifiers.platform;
        match key.key.as_str() {
            "escape" | "browserback" if !event.is_held => self.cancel_device_name(),
            key if selects(key) && !event.is_held => self.save_device_name(cx),
            "a" if command => draft.clear(),
            "v" if command => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    append_device_name(draft, &text);
                }
            }
            "backspace" => {
                if let Some((index, _)) = draft.grapheme_indices(true).next_back() {
                    draft.truncate(index);
                }
            }
            "space" if !command => append_device_name(draft, " "),
            input if !command && !key.modifiers.function => {
                if let Some(text) = key
                    .key_char
                    .as_deref()
                    .or_else(|| (input.chars().count() == 1).then_some(input))
                {
                    append_device_name(draft, text);
                }
            }
            _ => {}
        }
        true
    }

    fn storage_settings(&self, cx: &mut Context<Self>) -> Div {
        col()
            .gap_2()
            .child(self.setting_row(
                "Artwork and playlist cache",
                Some(
                    "Phonaris saves artwork and playlist track details on this device for faster loading.",
                ),
                self.button("Clear cache", Choice::ClearCache, cx),
            ))
            .when_some(
                if self.clearing {
                    Some("Clearing cache…")
                } else {
                    self.cache_message
                },
                |d, message| d.child(self.theme.hint().child(message)),
            )
    }

    fn about_settings(&self) -> Div {
        let t = self.theme;
        col()
            .gap_1()
            .child(self.setting_row(
                "Phonaris",
                Some("A hi-fi Spotify Connect interface for Apple Silicon macOS and x86-64 Linux."),
                t.hint().child(env!("CARGO_PKG_VERSION")),
            ))
            .child(self.setting_row(
                "Spotify Soloist",
                Some("The receiver handles sign-in, streaming, and audio output."),
                t.hint().child("Spotify Premium"),
            ))
    }

    pub(super) fn library_page(&self, width: f32, height: f32, cx: &mut Context<Self>) -> Div {
        self.deck(
            col()
                .gap_4()
                .child(
                    self.theme
                        .heading("Playlist library", width * 0.82, width * 0.043),
                )
                .child(self.library_settings(cx)),
            row()
                .child(self.button("← Back", Choice::Back, cx))
                .child(self.button("Now playing", Choice::Go(Playing), cx)),
            width,
            height,
        )
    }

    fn library_settings(&self, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let library = &self.library;
        let demo = std::env::var_os("PHONARIS_DEMO").is_some();
        let mut content = col().gap_3();
        if library.linked {
            content = content
                .child(text(20.).child("Spotify library linked"))
                .child(
                    t.hint()
                        .child("Anyone using this receiver can browse these playlists."),
                );
        } else if !demo {
            content = content
                .child(t.hint().child("Create a Spotify Web API app and add this redirect URI."))
                .child(text(18.).font_family(t.style().clock).child("http://127.0.0.1:8888/callback"))
                .child(t.hint().child("Paste the app’s Client ID here and approve access on this computer using your Spotify Connect account. Keep the client secret private."));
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
                    actions =
                        actions.child(self.button("Paste client ID", Choice::PasteClient, cx));
                }
                if demo || library.client.is_some() {
                    let label = if demo {
                        "Link demo library"
                    } else {
                        "Copy sign-in link"
                    };
                    actions = actions.child(self.primary(label, Choice::LinkLibrary, cx));
                }
            }
        }
        content
            .child(actions)
            .when_some(library.message, |d, msg| d.child(t.hint().child(msg)))
    }
}
