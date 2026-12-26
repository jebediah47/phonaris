mod theme;
use gpui::{
    App, Bounds, Context, FocusHandle, KeyDownEvent, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, rgb, size,
};
use soloist::{Control, Error, Playback, Session};
use theme::Theme;

#[cfg(target_os = "macos")]
gpui::actions!(phonaris, [Quit]);

enum Screen {
    Checking,
    Install,
    Key,
    Connect,
    Player(Playback),
    Unavailable,
}

#[derive(Clone, Copy)]
enum Action {
    Check,
    Install,
    Dashboard,
    Paste,
    Save,
    Start,
    ChangeKey,
    Control(Control),
}

struct Player {
    focus: FocusHandle,
    theme: Theme,
    preference_error: bool,
    choosing_theme: bool,
    session: Option<Session>,
    screen: Screen,
    key: Option<String>,
    message: Option<String>,
    progress: Option<&'static str>,
}

impl Player {
    fn request(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.progress.is_some() {
            return;
        }
        let label = match action {
            Action::Dashboard => {
                cx.open_url("https://developer.spotify.com/dashboard/soloist");
                return;
            }
            Action::Paste => {
                self.key = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .filter(|text| !text.trim().is_empty());
                self.message = self.key.is_none().then(|| Error::InvalidKey.to_string());
                cx.notify();
                return;
            }
            Action::Install => "Downloading Soloist…",
            Action::Save => "Saving key and starting Soloist…",
            Action::Start => "Starting Soloist…",
            Action::ChangeKey => "Stopping the Phonaris receiver…",
            Action::Check | Action::Control(_) => "Checking playback…",
        };
        let Some(mut session) = self.session.take() else {
            return;
        };
        let key = self.key.take();
        self.progress = Some(label);
        self.message = None;
        cx.notify();
        let response = cx.background_spawn(async move {
            let result = match action {
                Action::Install => session.install().await.map(|_| Screen::Key),
                Action::ChangeKey => session.stop_owned().await.map(|_| Screen::Key),
                Action::Save => session.start(key).await.map(Screen::Player),
                Action::Start => session.start(None).await.map(Screen::Player),
                Action::Check => session.playback(None).await.map(Screen::Player),
                Action::Control(control) => {
                    session.playback(Some(control)).await.map(Screen::Player)
                }
                _ => unreachable!(),
            };
            (session, result)
        });
        cx.spawn(async move |this, cx| {
            let (session, result) = response.await;
            this.update(cx, |player, cx| {
                player.progress = None;
                player.choosing_theme = false;
                player.screen = match result {
                    Ok(screen) => screen,
                    Err(Error::Missing) => Screen::Install,
                    Err(Error::Offline) if !session.owns_receiver() => Screen::Key,
                    Err(Error::Rejected) => Screen::Connect,
                    Err(error) => {
                        player.message = Some(error.to_string());
                        match error {
                            Error::Install | Error::Expired => Screen::Install,
                            Error::Startup | Error::Save | Error::InvalidKey => Screen::Key,
                            _ if session.owns_receiver() => Screen::Connect,
                            _ => Screen::Unavailable,
                        }
                    }
                };
                player.session = Some(session);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn theme_selector(&self, narrow: bool, cx: &mut Context<Self>) -> gpui::Div {
        let style = self.theme.style();
        div()
            .child(div().flex().gap_2().children(Theme::ALL.map(|theme| {
                let selected = self.theme == theme;
                theme
                    .base()
                    .id(theme.name())
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(narrow, |d| d.flex_col())
                    .gap_2()
                    .py_2()
                    .min_h(px(52.))
                    .border_2()
                    .border_color(rgb(if selected { style.active } else { 0x686f70 }))
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.82))
                    .child(theme.mark().w(px(38.)).h(px(24.)))
                    .child(
                        div()
                            .font_family("Manrope")
                            .text_size(px(if narrow { 11. } else { 14. }))
                            .child(theme.name()),
                    )
                    .on_click(cx.listener(move |player, _, _, cx| {
                        player.theme = theme;
                        player.preference_error = theme.save().is_err();
                        player.choosing_theme = player.preference_error;
                        cx.notify();
                    }))
            })))
            .when(self.preference_error, |d| {
                d.child("Could not save your theme. It will apply for this session.")
            })
    }

    fn button(
        &self,
        label: &'static str,
        action: Action,
        primary: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(label)
            .px_3()
            .min_h(px(40.))
            .flex()
            .items_center()
            .rounded_sm()
            .bg(rgb(if primary {
                self.theme.style().active
            } else {
                self.theme.style().text
            }))
            .text_color(rgb(self.theme.style().surface))
            .when(self.progress.is_some(), |button| button.opacity(0.55))
            .when(self.progress.is_none(), |button| {
                button
                    .cursor_pointer()
                    .hover(|style| style.opacity(0.8))
                    .on_click(cx.listener(move |player, _, _, cx| player.request(action, cx)))
            })
            .child(self.theme.label(label))
    }
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = self
            .theme
            .base()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|player, event: &KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                if matches!(player.screen, Screen::Key)
                    && key.key == "v"
                    && (key.modifiers.platform || key.modifiers.control)
                {
                    player.request(Action::Paste, cx);
                } else if matches!(player.screen, Screen::Player(_)) {
                    match key.key.as_str() {
                        "t" => {
                            player.choosing_theme = !player.choosing_theme;
                            cx.notify();
                        }
                        "escape" => {
                            player.choosing_theme = false;
                            cx.notify();
                        }
                        _ => {}
                    }
                }
            }));
        let style = self.theme.style();
        let owned = self.session.as_ref().is_some_and(Session::owns_receiver);
        let mut row = div().flex().flex_wrap().gap_2();
        let (status, title, detail) = match &self.screen {
            Screen::Checking => ("Connecting", "Spotify Soloist", ""),
            Screen::Install => {
                row = row
                    .child(self.button("Install Soloist", Action::Install, true, cx))
                    .child(self.button("Check again", Action::Check, false, cx));
                (
                    "Setup   /   01",
                    "Set up Spotify Soloist",
                    "Download the player from Spotify for this user, or add soloist to your PATH and check again.",
                )
            }
            Screen::Key => {
                row = row
                    .child(self.button("Get API key ↗", Action::Dashboard, false, cx))
                    .child(self.button(
                        if self.key.is_some() {
                            "Paste again"
                        } else {
                            "Paste key"
                        },
                        Action::Paste,
                        self.key.is_none(),
                        cx,
                    ));
                row = if self.key.is_some() {
                    row.child(self.button("Save and start", Action::Save, true, cx))
                } else {
                    row.child(self.button("Use saved key", Action::Start, false, cx))
                        .child(self.button("Refresh", Action::Check, false, cx))
                };
                (
                    "Setup   /   02",
                    "Connect your Spotify account",
                    if self.key.is_some() {
                        "••••••••   Key pasted. Saving replaces the key stored by Soloist on this computer."
                    } else {
                        "Generate a Soloist API key with Spotify Premium. Copy it, then paste it here. Soloist stores the key on this computer."
                    },
                )
            }
            Screen::Connect => {
                row = row.child(self.button("Check connection", Action::Check, true, cx));
                if owned {
                    row =
                        row.child(self.button("Stop and change key", Action::ChangeKey, false, cx));
                }
                (
                    "Setup   /   03",
                    "Choose a device in Spotify",
                    if owned {
                        "Open Spotify on the same network. In the devices menu, choose Phonaris, then check the connection here."
                    } else {
                        "Select your running Soloist device in Spotify Connect on the same network, then check the connection here."
                    },
                )
            }
            Screen::Unavailable => {
                row = row.child(self.button("Refresh", Action::Check, true, cx));
                (
                    "Unavailable",
                    "Check Spotify Soloist",
                    "If Soloist is already running, make sure it started with --ws 127.0.0.1:0.",
                )
            }
            Screen::Player(_) if self.choosing_theme => {
                return root
                    .id("appearance")
                    .overflow_y_scroll()
                    .child(
                        div()
                            .p_3()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .when(window.viewport_size().height >= px(180.), |d| {
                                d.child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .items_center()
                                        .child(self.theme.logo().w(px(144.)).h(px(28.)))
                                        .child(
                                            self.theme
                                                .label("Appearance")
                                                .text_color(rgb(style.active)),
                                        ),
                                )
                            })
                            .child(self.theme_selector(window.viewport_size().width < px(570.), cx))
                            .when(window.viewport_size().height >= px(220.), |d| {
                                d.child(
                                    div().text_sm().text_color(rgb(style.secondary)).child(
                                        "Choose a theme or press Esc to return to the player.",
                                    ),
                                )
                            }),
                    )
                    .into_any_element();
            }
            Screen::Player(state) => {
                let (label, control) = if state.status == "playing" {
                    ("Pause", Control::Pause)
                } else {
                    ("Play", Control::Play)
                };
                row = row
                    .child(self.button("Previous", Action::Control(Control::Previous), false, cx))
                    .child(self.button(label, Action::Control(control), true, cx))
                    .child(self.button("Next", Action::Control(Control::Next), false, cx))
                    .child(self.button("Refresh", Action::Check, false, cx));
                (
                    state.status.as_str(),
                    state.track.title.as_deref().unwrap_or("No track selected"),
                    "",
                )
            }
        };
        let narrow = window.viewport_size().width < px(570.);
        root.id("setup")
            .overflow_y_scroll()
            .child(
                div()
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(self.theme.logo().w(px(144.)).h(px(28.)))
                            .child(self.theme.label(status).text_color(rgb(style.active))),
                    )
                    .child(self.theme_selector(narrow, cx))
                    .child(
                        div()
                            .text_size(px(if narrow { 20. } else { 24. }))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .truncate()
                            .child(title.to_owned()),
                    )
                    .when(!detail.is_empty(), |d| {
                        d.child(
                            div()
                                .text_sm()
                                .text_color(rgb(style.secondary))
                                .child(detail),
                        )
                    })
                    .when_some(self.message.clone(), |d, m| {
                        d.child(div().text_sm().text_color(rgb(style.active)).child(m))
                    })
                    .when_some(self.progress, |d, m| {
                        d.child(div().text_sm().text_color(rgb(style.active)).child(m))
                    })
                    .child(row),
            )
            .into_any_element()
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        #[cfg(target_os = "macos")]
        {
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.bind_keys([gpui::KeyBinding::new("cmd-q", Quit, None)]);
            cx.set_menus([
                gpui::Menu::new("Phonaris").items([gpui::MenuItem::action("Quit Phonaris", Quit)])
            ]);
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        theme::load_fonts(cx);
        let dimensions = size(px(704.), px(344.));
        let bounds = Bounds::centered(None, dimensions, cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(360.), px(80.))),
                ..Default::default()
            },
            |window, cx| {
                window.set_window_title("Phonaris");
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    let mut player = Player {
                        focus,
                        theme: Theme::load(),
                        preference_error: false,
                        choosing_theme: false,
                        session: Some(Session::default()),
                        screen: Screen::Checking,
                        key: None,
                        message: None,
                        progress: None,
                    };
                    player.request(Action::Check, cx);
                    player
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
