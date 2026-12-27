mod display;
mod interface;
use interface::{Choice, Page};
use soloist::Track;
use std::cell::RefCell;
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
    scroll: gpui::ScrollHandle,
    theme: Theme,
    queue_focus: Option<usize>,
    owned: bool,
    preference_error: bool,
    page: Page,
    cursor: usize,
    keyboard_focus: bool,
    choices: RefCell<Vec<(Choice, gpui::ScrollAnchor)>>,
    dim: bool,
    last_input: std::time::Instant,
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
                        && (player.dim || state.status == PlaybackStatus::Playing)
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
        }
        if let Ok(Screen::Player(state)) = &result {
            self.queue_focus = self.queue_focus.map(|i| i.min(state.queue.len()));
        }
        if matches!(result, Err(Error::CommandFailed)) && matches!(self.screen, Screen::Player(_)) {
            self.message = Some(Error::CommandFailed.to_string());
            return;
        }
        self.message = None;
        let checking = matches!(self.screen, Screen::Checking);
        let entering = !matches!(self.screen, Screen::Player(_));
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

        if matches!(self.screen, Screen::Player(_)) {
            if entering {
                self.navigate(Page::Playing);
            }
        } else {
            self.key = None;
            self.queue_focus = None;
            self.page = if checking && matches!(self.screen, Screen::Install | Screen::Key) {
                Page::Welcome
            } else {
                Page::Setup
            };
            self.cursor = 0;
        }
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
        let dimensions = size(px(704.), px(540.));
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
                    let scroll = gpui::ScrollHandle::new();
                    let mut player = Player {
                        scroll,
                        focus,
                        theme: Theme::load(),
                        queue_focus: None,
                        owned: false,
                        preference_error: false,
                        page: Page::Setup,
                        cursor: 0,
                        keyboard_focus: false,
                        choices: RefCell::default(),
                        dim: false,
                        last_input: std::time::Instant::now(),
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
