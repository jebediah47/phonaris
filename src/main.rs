mod display;
mod player;
mod theme;
use futures_lite::future;
use gpui::{
    App, Bounds, Context, FocusHandle, KeyDownEvent, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, rgb, size,
};
use soloist::{ApiKey, Control, Error, Playback, PlaybackStatus, Session};
use std::time::Duration;
use theme::Theme;

#[cfg(target_os = "macos")]
gpui::actions!(phonaris, [Quit]);

enum Screen {
    Checking,
    Install,
    Key,
    Connect,
    Player(Box<Playback>),
    Unavailable,
}

#[derive(Clone)]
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
    queue_focus: Option<usize>,
    owned: bool,
    preference_error: bool,
    choosing_theme: bool,
    requests: async_channel::Sender<(Action, Option<ApiKey>)>,
    screen: Screen,
    key: Option<ApiKey>,
    message: Option<String>,
    progress: Option<&'static str>,
}

impl Player {
    fn tick(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let update = this.update(cx, |player, cx| {
                    if let Screen::Player(state) = &player.screen
                        && state.status == PlaybackStatus::Playing
                        && state.position_ms.is_some()
                    {
                        cx.notify();
                    }
                });
                if update.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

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
                    .and_then(|text| ApiKey::try_new(text).ok());
                self.message = self.key.is_none().then(|| Error::InvalidKey.to_string());
                cx.notify();
                return;
            }
            Action::Install => "Downloading Soloist…",
            Action::Save => "Saving key and starting Soloist…",
            Action::Start => "Connecting to Soloist…",
            Action::ChangeKey => "Stopping the Phonaris receiver…",
            Action::Check | Action::Control(_) => "Checking playback…",
        };
        if self.requests.try_send((action, self.key.take())).is_err() {
            return;
        }
        self.progress = Some(label);
        self.message = None;
        cx.notify();
    }

    async fn execute(
        session: &mut Session,
        action: Action,
        key: Option<ApiKey>,
    ) -> Result<Screen, Error> {
        let state = match action {
            Action::Install => return session.install().await.map(|_| Screen::Key),
            Action::ChangeKey => return session.stop_owned().await.map(|_| Screen::Key),
            Action::Save => session.start(key).await?,
            Action::Start => session.start(None).await?,
            Action::Check => session.playback(None).await?,
            Action::Control(control) => session.playback(Some(control)).await?,
            Action::Dashboard | Action::Paste => unreachable!(),
        };
        Ok(Screen::Player(Box::new(state)))
    }

    fn listen(requests: async_channel::Receiver<(Action, Option<ApiKey>)>, cx: &mut Context<Self>) {
        enum Input {
            Request(Result<(Action, Option<ApiKey>), async_channel::RecvError>),
            Update(Result<Box<Playback>, Error>),
        }
        let (updates, responses) = async_channel::bounded(1);
        let shutdown = updates.clone();
        let mut worker = Some(cx.background_spawn(async move {
            future::or(updates.closed(), async {
                let mut session = Session::default();
                loop {
                    let input =
                        future::or(async { Input::Request(requests.recv().await) }, async {
                            Input::Update(session.next_update().await.map(Box::new))
                        })
                        .await;
                    let (requested, result) = match input {
                        Input::Request(Err(_)) => break,
                        Input::Request(Ok((action, key))) => {
                            (true, Self::execute(&mut session, action, key).await)
                        }
                        Input::Update(Err(Error::Offline)) => (
                            false,
                            Self::execute(&mut session, Action::Check, None).await,
                        ),
                        Input::Update(update) => (false, update.map(Screen::Player)),
                    };
                    let owned = session.owns_receiver();
                    // A rejected command can still have consumed broadcasts.
                    if matches!(result, Err(Error::CommandFailed))
                        && let Some(state) = session.latest()
                        && updates
                            .send((false, owned, Ok(Screen::Player(Box::new(state.clone())))))
                            .await
                            .is_err()
                    {
                        break;
                    }
                    if updates.send((requested, owned, result)).await.is_err() {
                        break;
                    }
                }
            })
            .await;
        }));
        // The last window may already be gone when GPUI runs quit hooks.
        App::on_app_quit(cx, move |_| {
            shutdown.close();
            let worker = worker.take();
            async move {
                if let Some(worker) = worker {
                    worker.await;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while let Ok((requested, owned, result)) = responses.recv().await {
                if this
                    .update(cx, |player, cx| {
                        player.apply_update(requested, owned, result);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn apply_update(&mut self, requested: bool, owned: bool, result: Result<Screen, Error>) {
        self.owned = owned;
        if requested {
            self.progress = None;
            self.queue_focus = None;
            self.choosing_theme = false;
        } else if let Ok(Screen::Player(state)) = &result {
            self.queue_focus = self.queue_focus.map(|i| i.min(state.queue.len()));
        }
        if matches!(result, Err(Error::CommandFailed)) && matches!(self.screen, Screen::Player(_)) {
            self.message = Some(Error::CommandFailed.to_string());
            return;
        }
        self.message = None;
        self.screen = match result {
            Ok(screen) => screen,
            Err(Error::Missing) => Screen::Install,
            Err(Error::Offline) if !owned => Screen::Key,
            Err(Error::Rejected) => Screen::Connect,
            Err(error) => {
                self.message = Some(error.to_string());
                match error {
                    Error::Install | Error::Expired => Screen::Install,
                    Error::Startup | Error::Save | Error::InvalidKey => Screen::Key,
                    _ if owned => Screen::Connect,
                    _ => Screen::Unavailable,
                }
            }
        };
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
                    .on_click(
                        cx.listener(move |player, _, _, cx| player.request(action.clone(), cx)),
                    )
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
            .on_key_down(cx.listener(|player, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if matches!(player.screen, Screen::Key)
                    && key.key == "v"
                    && (key.modifiers.platform || key.modifiers.control)
                {
                    player.request(Action::Paste, cx);
                } else if let Screen::Player(state) = &player.screen {
                    match key.key.as_str() {
                        "space" => player.request(Action::Control(Self::toggle(state)), cx),
                        "m" if !window.is_fullscreen() => {
                            let current = window.viewport_size();
                            if current.width < px(540.) || current.height < px(264.) {
                                window.resize(size(px(704.), px(264.)));
                            } else {
                                window.resize(size(px(360.), px(80.)));
                            }
                        }
                        "t" => {
                            player.choosing_theme = !player.choosing_theme;
                            cx.notify();
                        }
                        "escape" => {
                            player.choosing_theme = false;
                            player.queue_focus = None;
                            cx.notify();
                        }
                        "q" => player.show_queue(state.index, cx),
                        "r" => player.request(Action::Check, cx),
                        "up" | "down" => {
                            let current = player.queue_focus.unwrap_or(state.index);
                            player.queue_focus = Some(if key.key == "up" {
                                current.saturating_sub(1)
                            } else {
                                (current + 1).min(state.queue.len())
                            });
                            cx.notify();
                        }
                        "enter" => {
                            let selection = player
                                .queue_focus
                                .and_then(|index| state.tracks().nth(index))
                                .and_then(|track| track.play());
                            if let Some(control) = selection {
                                player.request(Action::Control(control), cx)
                            }
                        }
                        _ => {}
                    }
                }
            }));
        let style = self.theme.style();
        let owned = self.owned;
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
                        "Open Spotify on the same network. In the devices menu, choose Phonaris."
                    } else {
                        "Select your running Soloist device in Spotify Connect on the same network."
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
                return root
                    .child(self.playback(state, window, cx))
                    .into_any_element();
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
                            .child(title),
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
                    let (requests, receiver) = async_channel::bounded(1);
                    Player::listen(receiver, cx);
                    let mut player = Player {
                        focus,
                        theme: Theme::load(),
                        queue_focus: None,
                        owned: false,
                        preference_error: false,
                        choosing_theme: false,
                        requests,
                        screen: Screen::Checking,
                        key: None,
                        message: None,
                        progress: None,
                    };
                    Player::tick(cx);
                    player.request(Action::Start, cx);
                    player
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
