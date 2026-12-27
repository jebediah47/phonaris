mod artwork;
mod display;
mod interface;
mod library;
mod media;
mod playlist;
mod receiver;
mod scrollbar;
mod spotify;
use interface::{Choice, HomeFocus, Page, PlayingReturn};
use soloist::{CoverUrl, Track};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
mod motion;
use motion::Focus;
mod player;
mod preferences;
mod progress;
use progress::{Layout, Progress};
mod theme;
use futures_lite::future;
use gpui::{
    App, Bounds, Context, FocusHandle, KeyDownEvent, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, rgb, size,
};
use soloist::{ApiKey, Control, Error, Playback, PlaybackStatus, Session};
use std::time::Duration;
use theme::Theme;

const APP_ID: &str = "io.github.jebediah47.Phonaris";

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
    Paste,
    Save,
    Start,
    Rename(String),
    ChangeKey,
    Control(Control),
}

struct Player {
    motion: motion::Motion,
    focus: FocusHandle,
    bar: gpui::Entity<Progress>,
    title_scroll: gpui::Entity<display::Marquee>,
    subtitle_scroll: gpui::Entity<display::Marquee>,
    window_visible: bool,
    scroll: gpui::ScrollHandle,
    playlist_scroll: gpui::ScrollHandle,
    queue_scroll: gpui::UniformListScrollHandle,
    playlist_view: Option<playlist::PlaylistView>,
    playlist_playback: Option<gpui::Task<()>>,
    media_keys: Option<media::MediaKeys>,
    receiver_name: Option<preferences::ReceiverName>,
    receiver_name_edit: Option<String>,
    theme: Theme,
    on_screen_keyboard: bool,
    queue_focus: Option<usize>,
    owned: bool,
    preference_error: bool,
    page: Page,
    exit_prompt: Option<interface::ExitChoice>,
    settings_return: Page,
    playing_return: Option<PlayingReturn>,
    home_return_focus: Option<HomeFocus>,
    cursor: usize,
    keyboard_focus: bool,
    choices: RefCell<Vec<(Choice, gpui::ScrollAnchor)>>,
    dim: bool,
    last_input: std::time::Instant,
    library: library::Library,
    playlists: Vec<Track>,
    recent: Vec<Track>,
    cache: Arc<artwork::Cache>,
    clearing: bool,
    cache_message: Option<&'static str>,
    covers: HashMap<CoverUrl, artwork::Cover>,
    visible_covers: Rc<RefCell<HashSet<CoverUrl>>>,
    pending_skip: Option<isize>,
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
                    if player.window_visible
                        && let Screen::Player(state) = &player.screen
                        && (player.dim
                            || (matches!(player.page, Page::Playing | Page::Home)
                                && state.status == PlaybackStatus::Playing))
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
            Action::Rename(_) => "Restarting the Spotify receiver…",
            Action::ChangeKey => "Stopping the Phonaris receiver…",
            Action::Check | Action::Control(_) => "Checking playback…",
        };
        let skip = match action {
            Action::Control(Control::Previous) => Some(-1),
            Action::Control(Control::Next) => Some(1),
            _ => None,
        };
        if self.requests.try_send((action, self.key.take())).is_err() {
            return;
        }
        self.pending_skip = skip;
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
            Action::Rename(name) => session.rename(name).await?,
            Action::Check => session.playback(None).await?,
            Action::Control(control) => session.playback(Some(control)).await?,
            Action::Paste => unreachable!(),
        };
        Ok(Screen::Player(Box::new(state)))
    }

    fn listen(
        requests: async_channel::Receiver<(Action, Option<ApiKey>)>,
        receiver_name: Option<String>,
        cx: &mut Context<Self>,
    ) {
        enum Input {
            Request(Result<(Action, Option<ApiKey>), async_channel::RecvError>),
            Update(Result<Box<Playback>, Error>),
        }
        let (updates, responses) = async_channel::bounded(1);
        let shutdown = updates.clone();
        let mut worker = Some(cx.background_spawn(async move {
            future::or(updates.closed(), async {
                let mut saved_volume = preferences::load_volume();
                let mut last_volume = saved_volume;
                let mut session = Session::with_device_name(receiver_name);
                session.set_initial_volume(last_volume);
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
                    if owned && let Some(volume) = session.latest().and_then(|state| state.volume) {
                        session.set_initial_volume(Some(volume));
                        if saved_volume != Some(volume) {
                            match preferences::save_volume(volume) {
                                Ok(()) => saved_volume = Some(volume),
                                Err(error) if last_volume != Some(volume) => {
                                    eprintln!("Could not save receiver volume: {error}");
                                }
                                Err(_) => {}
                            }
                        }
                        last_volume = Some(volume);
                    }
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
                        let entering = !matches!(player.screen, Screen::Player(_));
                        player.apply_update(requested, owned, result, cx);
                        player.update_now_playing(cx);
                        if requested {
                            player.pending_skip = None;
                        }
                        if entering && matches!(player.screen, Screen::Player(_)) {
                            player.library.fetch(0, None, cx);
                        }
                        player.refresh_progress(cx);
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

    fn apply_update(
        &mut self,
        requested: bool,
        owned: bool,
        result: Result<Screen, Error>,
        cx: &mut Context<Self>,
    ) {
        self.owned = owned;
        if requested {
            self.progress = None;
        }
        if let Ok(Screen::Player(state)) = &result {
            let previous = if let Screen::Player(old) = &self.screen {
                remember_previous_track(&mut self.recent, &old.track, &state.track);
                if self.page == Page::Playing {
                    self.motion.change_track(&old.track, &state.track);
                }
                Some(old.as_ref())
            } else {
                self.media_keys = media::MediaKeys::attach(cx);
                None
            };
            if let Some(keys) = &mut self.media_keys {
                keys.sync(previous, state);
            }
            if let Some(playlist) = &state.playlist {
                remember(&mut self.playlists, playlist);
            }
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

        if let Screen::Player(state) = &self.screen {
            if entering {
                self.navigate(if state.status == PlaybackStatus::Playing {
                    Page::Playing
                } else {
                    Page::Home
                });
            }
        } else {
            self.exit_prompt = None;
            self.media_keys = None;
            self.recent.clear();
            self.playlists.clear();
            self.playlist_view = None;
            self.playing_return = None;
            self.home_return_focus = None;
            if self.playlist_playback.take().is_some() {
                self.progress = None;
            }

            self.key = None;
            self.receiver_name_edit = None;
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

fn remember(history: &mut Vec<Track>, item: &Track) {
    if item.uri().is_some() && item.title.is_some() {
        history.retain(|track| !track.same_item(item));
        history.insert(0, item.clone());
        history.truncate(5);
    }
}

fn remember_previous_track(history: &mut Vec<Track>, previous: &Track, current: &Track) {
    if !previous.same_item(current) {
        history.retain(|track| !track.same_item(current));
        remember(history, previous);
    }
}

#[test]
fn recently_played_records_finished_tracks_and_hides_replays() {
    let track = |name| {
        Track::try_from(serde_json::json!({
            "uri": format!("spotify:track:{name}"),
            "decorations": {"identity": {"name": name}},
        }))
        .expect("demo track")
    };
    let mut recent = Vec::new();
    let orbit = track("Orbit");
    let daybreak = track("Daybreak");
    remember_previous_track(&mut recent, &Track::default(), &orbit);
    remember_previous_track(&mut recent, &orbit, &orbit);
    assert!(recent.is_empty());

    remember_previous_track(&mut recent, &orbit, &daybreak);
    assert_eq!(recent.as_slice(), std::slice::from_ref(&orbit));

    remember_previous_track(&mut recent, &daybreak, &orbit);
    assert_eq!(recent, [daybreak]);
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
        let dimensions = size(px(1152.), px(648.));
        let bounds = Bounds::centered(None, dimensions, cx);
        cx.open_window(
            WindowOptions {
                app_id: Some(APP_ID.into()),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(840.), px(475.))),
                ..Default::default()
            },
            |window, cx| {
                window.set_window_title("Phonaris");
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    let (requests, receiver) = async_channel::bounded(1);
                    let receiver_name = preferences::receiver_name();
                    Player::listen(
                        receiver,
                        receiver_name
                            .as_ref()
                            .map(|name| name.advertised().to_owned()),
                        cx,
                    );
                    let scroll = gpui::ScrollHandle::new();
                    let mut player = Player {
                        scroll,
                        playlist_scroll: Default::default(),
                        queue_scroll: Default::default(),
                        playlist_view: None,
                        playlist_playback: None,
                        media_keys: None,
                        receiver_name,
                        receiver_name_edit: None,
                        motion: Default::default(),
                        focus,
                        bar: cx.new(|_| Progress::default()),
                        title_scroll: cx.new(|_| display::Marquee::default()),
                        subtitle_scroll: cx.new(|_| display::Marquee::default()),
                        window_visible: window.is_visible(),
                        theme: Theme::load(),
                        on_screen_keyboard: preferences::load_on_screen_keyboard(),
                        queue_focus: None,
                        owned: false,
                        preference_error: false,
                        page: Page::Setup,
                        exit_prompt: None,
                        settings_return: Page::Setup,
                        playing_return: None,
                        home_return_focus: None,
                        cursor: 0,
                        keyboard_focus: false,
                        choices: RefCell::default(),
                        dim: false,
                        last_input: std::time::Instant::now(),
                        library: library::Library::new(),
                        playlists: vec![],
                        recent: vec![],
                        cache: Default::default(),
                        clearing: false,
                        cache_message: None,
                        covers: Default::default(),
                        visible_covers: Default::default(),
                        pending_skip: None,
                        requests,
                        screen: Screen::Checking,
                        key: None,
                        message: None,
                        progress: None,
                    };
                    let owner = cx.weak_entity();
                    window
                        .observe_window_visibility(move |visibility, _, cx| {
                            let _ = owner.update(cx, |p, cx| {
                                p.window_visible = visibility.is_visible();
                                if p.window_visible {
                                    p.refresh_progress(cx);
                                    cx.notify();
                                }
                                for view in [&p.title_scroll, &p.subtitle_scroll] {
                                    view.update(cx, |marquee, cx| {
                                        marquee.hide();
                                        cx.notify();
                                    });
                                }
                            });
                        })
                        .detach();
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
