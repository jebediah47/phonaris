use super::*;
use gpui::{
    Div, FontWeight, Pixels, Point, ScrollStrategy, Stateful, UniformListScrollHandle, uniform_list,
};
use interface::{col, row, text};
use soloist::SpotifyUri;
use spotify::PlaylistItem;
use std::time::{Duration, Instant};

pub(crate) mod cache;
mod search;
mod view;

use search::Search;
pub use search::SearchAction;

const ROW_HEIGHT: f32 = 4.;

const TRACK_FRESHNESS: Duration = Duration::from_secs(5 * 60);

enum PlaybackStart {
    Item { position: usize, uri: SpotifyUri },
    Queue(Vec<SpotifyUri>),
}

enum Source {
    Playlist(Track),
    LikedSongs,
}

impl Source {
    fn track(&self) -> Option<&Track> {
        match self {
            Self::Playlist(track) => Some(track),
            Self::LikedSongs => None,
        }
    }

    fn uri(&self) -> Option<&SpotifyUri> {
        self.track().and_then(Track::uri)
    }
}

pub struct PlaylistView {
    source: Source,
    home_cursor: usize,
    home_index: usize,
    home_scroll: Point<Pixels>,
    tracks: PlaylistTracks,
    playback_error: Option<&'static str>,
    pub(crate) focused_track: Option<usize>,
    list: UniformListScrollHandle,
    search: Search,
}

pub(crate) struct PlaylistTracks {
    items: Arc<Vec<PlaylistItem>>,
    total_ms: Option<u64>,
    total: Option<usize>,
    next: Option<usize>,
    loading: Option<gpui::Task<()>>,
    error: Option<&'static str>,
    first_page_loaded: Option<Instant>,
    cached_complete: Option<bool>,
    skip_disk_read: bool,
}

impl Default for PlaylistTracks {
    fn default() -> Self {
        Self {
            items: Arc::default(),
            total_ms: None,
            total: None,
            next: Some(0),
            loading: None,
            error: None,
            first_page_loaded: None,
            cached_complete: None,
            skip_disk_read: false,
        }
    }
}

impl PlaylistTracks {
    pub fn contains(&self, track: &Track) -> bool {
        track
            .uri()
            .is_some_and(|uri| self.items.iter().any(|item| item.uri.as_ref() == Some(uri)))
    }

    fn reopen(&mut self, now: Instant) {
        if self.loading.is_some() {
            return;
        }
        if self
            .first_page_loaded
            .is_some_and(|loaded| now.duration_since(loaded) >= TRACK_FRESHNESS)
        {
            if self.cached_complete.is_some() {
                self.next = Some(0);
            } else {
                *self = Self::default();
            }
        } else if self.next.is_some() {
            // Saved tracks can shift between visits. Show the cached rows while restarting pagination.
            self.next = Some(0);
        }
    }

    pub(crate) fn refresh(&mut self) {
        *self = Self {
            skip_disk_read: true,
            ..Self::default()
        };
    }

    fn store_page(
        &mut self,
        offset: usize,
        items: Vec<PlaylistItem>,
        next: Option<usize>,
        search: Option<&mut Search>,
    ) {
        if offset == 0 {
            if let Some(search) = search {
                search.results.clear();
                search.extend(0, &items);
            }
            self.items = Arc::new(items);
            self.cached_complete = None;
            self.first_page_loaded = Some(Instant::now());
        } else {
            if let Some(search) = search {
                search.extend(self.items.len(), &items);
            }
            Arc::make_mut(&mut self.items).extend(items);
        }
        self.next = next;
        self.total_ms = if next.is_none() {
            self.items.iter().try_fold(0u64, |sum, item| {
                sum.checked_add(item.duration_ms?.into_inner())
            })
        } else {
            None
        };
    }
}

impl PlaylistView {
    fn liked_songs(&self) -> bool {
        matches!(self.source, Source::LikedSongs)
    }

    fn tracks<'a>(&'a self, library: &'a library::Library) -> &'a PlaylistTracks {
        if self.liked_songs() {
            &library.liked_songs
        } else {
            &self.tracks
        }
    }

    fn len(&self, tracks: &PlaylistTracks) -> usize {
        if self.search.active() {
            self.search.results.len()
        } else {
            tracks.items.len()
        }
    }

    fn source_index(&self, row: usize, tracks: &PlaylistTracks) -> Option<usize> {
        if self.search.active() {
            self.search
                .results
                .get(row)
                .copied()
                .filter(|&index| index < tracks.items.len())
        } else {
            (row < tracks.items.len()).then_some(row)
        }
    }

    fn scroll_handle(&self) -> &UniformListScrollHandle {
        if self.search.active() {
            &self.search.list
        } else {
            &self.list
        }
    }
}

impl Player {
    pub fn open_playlist(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let source = if let Some(index) = index {
            let Some(playlist) = self.library.items(&self.playlists).get(index).cloned() else {
                return;
            };
            Source::Playlist(playlist)
        } else {
            self.library.liked_songs.reopen(Instant::now());
            Source::LikedSongs
        };
        let home_cursor = self
            .choices
            .borrow()
            .iter()
            .position(|(choice, _)| match choice {
                Choice::OpenPlaylist(i) => Some(*i) == index,
                Choice::OpenLikedSongs => index.is_none(),
                _ => false,
            })
            .unwrap_or(self.cursor);
        self.playlist_view = Some(PlaylistView {
            source,
            home_cursor,
            home_index: index.map_or(0, |index| index + 1),
            home_scroll: self.scroll.offset(),
            tracks: PlaylistTracks::default(),
            playback_error: None,
            focused_track: None,
            list: UniformListScrollHandle::new(),
            search: Search::default(),
        });
        self.navigate(Page::Playlist);
        self.load_playlist(cx);
    }

    pub fn close_playlist(&mut self) {
        let view = self.playlist_view.take();
        self.navigate(Page::Home);
        if let Some(view) = view {
            let index = match view.source {
                Source::Playlist(playlist) => self
                    .library
                    .items(&self.playlists)
                    .iter()
                    .position(|track| track.same_item(&playlist))
                    .map(|index| index + 1),
                Source::LikedSongs => Some(0),
            };
            if let Some(index) = index {
                self.cursor = view.home_cursor.saturating_sub(view.home_index) + index;
                self.scroll.set_offset(view.home_scroll);
                self.playlist_scroll.scroll_to_item(index);
                self.keyboard_focus = true;
            }
        }
    }

    pub fn load_playlist(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.playlist_view else {
            return;
        };
        self.load_tracks(view.liked_songs(), view.source.uri().cloned(), cx);
    }

    pub(crate) fn prefetch_liked_songs(&mut self, cx: &mut Context<Self>) {
        if self.library.liked_songs.first_page_loaded.is_none() {
            self.load_tracks(true, None, cx);
        }
    }

    pub(crate) fn close_library_playlist(&mut self) {
        if self.page == Page::Playlist {
            self.close_playlist();
        } else {
            self.playlist_view = None;
        }
    }

    fn loading_tracks(
        &mut self,
        liked: bool,
    ) -> Option<(&mut PlaylistTracks, Option<&mut Search>)> {
        let view = self
            .playlist_view
            .as_mut()
            .filter(|view| view.liked_songs() == liked);
        if liked {
            Some((
                &mut self.library.liked_songs,
                view.map(|view| &mut view.search),
            ))
        } else {
            view.map(|view| (&mut view.tracks, Some(&mut view.search)))
        }
    }

    fn load_tracks(&mut self, liked: bool, playlist: Option<SpotifyUri>, cx: &mut Context<Self>) {
        let tracks = if liked {
            &mut self.library.liked_songs
        } else if let Some(view) = &mut self.playlist_view {
            &mut view.tracks
        } else {
            return;
        };
        let Some(mut offset) = tracks.next.filter(|_| tracks.loading.is_none()) else {
            return;
        };
        if !self.library.linked {
            tracks.error = Some("Link your Spotify library to browse tracks.");
            return;
        }
        tracks.error = None;
        let demo = std::env::var_os("PHONARIS_DEMO").is_some();
        let cached = self.library.access.clone();
        let disk = self.library.track_cache.clone().filter(|_| !self.clearing);
        let started_at_first_page = offset == 0;
        let read_disk = started_at_first_page
            && tracks.items.is_empty()
            && tracks.cached_complete.is_none()
            && !tracks.skip_disk_read;
        let mut refreshing = tracks.cached_complete == Some(true);
        tracks.loading = Some(cx.spawn(async move |owner, cx| {
            let result = async {
                if read_disk && let Some(cache) = &disk {
                    let cache = cache.clone();
                    let source = playlist.clone();
                    if let Some((snapshot, age)) = cx
                        .background_spawn(async move { cache.read(source.as_ref()) })
                        .await
                    {
                        refreshing = snapshot.complete;
                        let needs_refresh = !snapshot.complete || age >= TRACK_FRESHNESS;
                        let visible = owner
                            .update(cx, |p, cx| {
                                let Some((tracks, search)) = p.loading_tracks(liked) else {
                                    return false;
                                };
                                let visible = search.is_some();
                                tracks.store_page(
                                    0,
                                    snapshot.items,
                                    (!snapshot.complete).then_some(0),
                                    search,
                                );
                                tracks.next = needs_refresh.then_some(0);
                                tracks.first_page_loaded = Instant::now().checked_sub(age);
                                tracks.cached_complete = Some(snapshot.complete);
                                if visible || liked {
                                    cx.notify();
                                }
                                visible
                            })
                            .unwrap_or(false);
                        if !visible || !needs_refresh {
                            return Ok(());
                        }
                    }
                }
                let tokens = if demo {
                    None
                } else {
                    Some(library::access(cached, cx).await?)
                };
                let mut refreshed = Vec::new();
                loop {
                    let (mut items, next, total) = match (&tokens, &playlist) {
                        (Some(tokens), Some(playlist)) => {
                            spotify::playlist_items(&tokens.access, playlist, offset).await?
                        }
                        (Some(tokens), None) => {
                            spotify::liked_items(&tokens.access, offset).await?
                        }
                        (None, _) => {
                            let (items, next) = spotify::demo_items(offset);
                            (items, next, None)
                        }
                    };
                    let page_offset = if refreshing {
                        refreshed.append(&mut items);
                        if let Some(next) = next {
                            let visible = owner
                                .update(cx, |p, _| {
                                    p.loading_tracks(liked)
                                        .is_some_and(|(_, search)| search.is_some())
                                })
                                .unwrap_or(false);
                            if !visible {
                                return Ok(());
                            }
                            offset = next;
                            continue;
                        }
                        items = std::mem::take(&mut refreshed);
                        0
                    } else {
                        offset
                    };
                    let complete = next.is_none();
                    let save_page =
                        disk.is_some() && started_at_first_page && (page_offset == 0 || complete);
                    let (keep_loading, snapshot) = owner
                        .update(cx, |p, cx| {
                            if page_offset == 0
                                && let Some(view) = p
                                    .playlist_view
                                    .as_mut()
                                    .filter(|view| view.liked_songs() == liked)
                            {
                                view.focused_track = None;
                                if view.playback_error == Some(spotify::PLAYLIST_CHANGED) {
                                    view.playback_error = None;
                                }
                            }
                            let Some((tracks, search)) = p.loading_tracks(liked) else {
                                return (false, None);
                            };
                            let visible = search.is_some();
                            tracks.store_page(page_offset, items, next, search);
                            tracks.total = total;
                            if visible || liked {
                                cx.notify();
                            }
                            (visible, save_page.then(|| tracks.items.clone()))
                        })
                        .unwrap_or_default();
                    if let (Some(items), Some(cache)) = (snapshot, &disk) {
                        let cache = cache.clone();
                        let source = playlist.clone();
                        cx.background_spawn(async move {
                            let _ = cache.write(source.as_ref(), &items, complete);
                        })
                        .detach();
                    }
                    let Some(next) = next.filter(|_| keep_loading) else {
                        break;
                    };
                    offset = next;
                }
                Ok(())
            }
            .await;
            let _ = owner.update(cx, |p, cx| {
                if let Some(view) = p
                    .playlist_view
                    .as_mut()
                    .filter(|view| view.liked_songs() == liked)
                    && view.playback_error == Some(spotify::PLAYLIST_CHANGED)
                {
                    view.playback_error = None;
                }
                if let Some((tracks, search)) = p.loading_tracks(liked) {
                    tracks.error = result.err();
                    if liked && tracks.error.is_some() {
                        tracks.next = Some(0);
                    }
                    tracks.loading = None;
                    if search.is_some() {
                        cx.notify();
                    }
                }
            });
        }));
    }

    pub fn play_liked_songs(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &self.playlist_view
            && view.liked_songs()
            && let Some(index) = self
                .library
                .liked_songs
                .items
                .iter()
                .position(|item| item.uri.is_some())
        {
            self.play_playlist_item(index, None, cx);
        }
    }

    pub fn shuffle_playlist(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &self.playlist_view {
            let queue = spotify::shuffled_queue(&view.tracks(&self.library).items);
            self.start_playlist_playback(PlaybackStart::Queue(queue), cx);
        }
    }

    fn play_playlist_item(
        &mut self,
        index: usize,
        displayed_uri: Option<&SpotifyUri>,
        cx: &mut Context<Self>,
    ) {
        if self.progress.is_some() {
            return;
        }
        let Some(view) = &mut self.playlist_view else {
            return;
        };
        let tracks = view.tracks(&self.library);
        let Some(item) = tracks.items.get(index) else {
            return;
        };
        if displayed_uri.is_some_and(|uri| item.uri.as_ref() != Some(uri)) {
            return;
        }
        let Some(uri) = item.uri.clone() else {
            view.playback_error = Some("This track is unavailable.");
            cx.notify();
            return;
        };
        let start = if view.liked_songs() {
            PlaybackStart::Queue(spotify::liked_playback_queue(&tracks.items[index..]))
        } else {
            PlaybackStart::Item {
                position: item.position,
                uri,
            }
        };
        self.start_playlist_playback(start, cx);
    }

    fn start_playlist_playback(&mut self, start: PlaybackStart, cx: &mut Context<Self>) {
        if self.progress.is_some() {
            return;
        }
        let Some(view) = &mut self.playlist_view else {
            return;
        };
        let playlist = view.source.uri().cloned();
        let first = match &start {
            PlaybackStart::Item { uri, .. } => uri,
            PlaybackStart::Queue(queue) => {
                let Some(first) = queue.first() else { return };
                first
            }
        };
        let tracks = view.tracks(&self.library);
        let total = if tracks.next.is_none() || tracks.cached_complete == Some(true) {
            Some(tracks.items.len())
        } else {
            tracks.total
        };
        let mut order = {
            let (source, selected) = match start {
                PlaybackStart::Item { position, .. } => (playlist.clone(), Some(position)),
                PlaybackStart::Queue(_) => (None, None),
            };
            let uris = tracks
                .items
                .iter()
                .map(|item| {
                    let uri = item.uri.as_ref()?;
                    if let PlaybackStart::Queue(queue) = &start
                        && !queue.contains(uri)
                    {
                        return None;
                    }
                    Some(uri.clone())
                })
                .collect();
            spotify::TrackOrder {
                source,
                uris,
                total,
                selected,
            }
        };
        if std::env::var_os("PHONARIS_DEMO").is_some() {
            let control = Control::QueueItem(first.clone());
            self.navigate(Page::Playing);
            self.request(Action::Control(control), cx);
            return;
        }
        let Screen::Player(state) = &self.screen else {
            return;
        };
        let Some(device) = self
            .receiver_name
            .as_ref()
            .and_then(|name| name.active(state.active_device.as_deref()))
            .map(str::to_owned)
        else {
            view.playback_error = Some(
                "Select the Phonaris receiver shown in Connection in Spotify Connect before choosing a track.",
            );
            cx.notify();
            return;
        };
        let cached = self.library.access.clone();
        view.playback_error = None;
        self.progress = Some("Starting track…");
        self.playlist_playback = Some(cx.spawn(async move |owner, cx| {
            let result = async {
                let tokens = library::access(cached, cx).await?;
                let receiver_still_active = || {
                    owner.update(cx, |p, _| {
                        p.library.linked
                            && p.page == Page::Playlist
                            && matches!(&p.screen, Screen::Player(state) if state.active_device.as_ref() == Some(&device))
                    }).unwrap_or(false)
                };
                match start {
                    PlaybackStart::Item { position, uri } => {
                        let source = playlist.as_ref().ok_or(spotify::PLAYLIST_CHANGED)?;
                        spotify::start_playlist_item(&tokens.access, &device, source, position, &uri, receiver_still_active).await
                    }
                    PlaybackStart::Queue(queue) => {
                        spotify::start_queue(&tokens.access, &device, &queue, receiver_still_active).await.map(|()| None)
                    }
                }
            }
            .await;
            let _ = owner.update(cx, |p, cx| {
                p.playlist_playback = None;
                p.progress = None;
                if p.page == Page::Playlist
                    && p.playlist_view.as_ref().is_some_and(|view| view.source.uri() == playlist.as_ref())
                {
                    match result {
                        Ok(verified_total) => {
                            order.total = verified_total.or(order.total);
                            p.library.started = Some(order);
                            p.update_now_playing(cx);
                            p.navigate(Page::Playing);
                            p.request(Action::Check, cx);
                        }
                        Err(error) => {
                            let refresh = error == spotify::PLAYLIST_CHANGED;
                            if let Some(view) = &mut p.playlist_view {
                                view.playback_error = Some(error);
                                if refresh {
                                    let complete = view.tracks.cached_complete == Some(true)
                                        || view.tracks.next.is_none();
                                    view.tracks.loading = None;
                                    view.tracks.cached_complete = complete.then_some(true);
                                    view.tracks.next = Some(0);
                                }
                            }
                            if refresh {
                                p.load_playlist(cx);
                            }
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn handle_playlist_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let count = self.choices.borrow().len();
        let Some(view) = &mut self.playlist_view else {
            return false;
        };
        let tracks = view.tracks(&self.library);
        let len = view.len(tracks);
        let row_height = window.pixel_snap(window.rem_size() * ROW_HEIGHT);
        if let Some(scroll) = scrollbar::PageScroll::from_key(key) {
            let list = view.scroll_handle();
            let handle = list.0.borrow().base_handle.clone();
            if let Some(index) = view.focused_track.filter(|_| len > 0) {
                let viewport = handle.bounds().size.height;
                let rows = ((viewport / row_height) as usize).max(1);
                let index = if self.motion.keyboard_scrolling() {
                    index
                } else {
                    scrollbar::visible_row(&handle, index, row_height, len - 1)
                };
                let next = scroll.index(index, rows, len - 1);
                list.scroll_to_item(next, ScrollStrategy::Nearest);
                view.focused_track = Some(next);
            } else {
                scroll.apply(&handle);
            }
            return true;
        }
        if let Some(focus) = view.focused_track {
            let visible = scrollbar::visible_row(
                &view.scroll_handle().0.borrow().base_handle,
                focus,
                row_height,
                len.saturating_sub(1),
            );
            let index = if self.motion.keyboard_scrolling() {
                focus
            } else {
                visible
            };
            let next = match key {
                "left" => {
                    view.focused_track = None;
                    self.cursor = 1;
                    return true;
                }
                "up" => index.checked_sub(1),
                "down" | "right" | "tab" => (index + 1 < len).then_some(index + 1),
                "return" | "enter" | "select" => {
                    if visible != focus {
                        if !self.motion.keyboard_scrolling() {
                            view.focused_track = Some(visible);
                        }
                    } else if let Some(source) = view.source_index(focus, tracks) {
                        self.play_playlist_item(source, None, cx);
                    }
                    return true;
                }
                _ => return false,
            };
            view.focused_track = next;
            if let Some(next) = next {
                let list = view.scroll_handle();
                let state = list.0.borrow();
                if let Some(size) = state.last_item_size {
                    let handle = &state.base_handle;
                    let top = row_height * next;
                    let bottom = top + row_height;
                    let y = handle.offset().y.min(-bottom + size.item.height).max(-top);
                    self.motion.scroll_to(handle, y, row_height);
                } else {
                    drop(state);
                    list.scroll_to_item(next, ScrollStrategy::Nearest);
                }
            } else {
                self.cursor = if key == "up" {
                    count.saturating_sub(1)
                } else {
                    0
                };
            }
            return true;
        }
        let enter_list = matches!(self.choices.borrow().get(self.cursor),
            Some((Choice::ShufflePlaylist, _)) if key == "right");
        if len != 0
            && (enter_list || (self.cursor + 1 == count && matches!(key, "down" | "right" | "tab")))
        {
            view.focused_track = Some(0);
            self.motion.reset_playlist_scroll(view.scroll_handle());
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liked_songs_keep_loaded_metadata_while_restarting_an_incomplete_load() {
        let now = Instant::now();
        let (items, next) = spotify::demo_items(0);
        let mut tracks = PlaylistTracks {
            items: Arc::new(items),
            next,
            first_page_loaded: Some(now),
            ..PlaylistTracks::default()
        };

        tracks.reopen(now + Duration::from_secs(30));
        assert_eq!(tracks.next, Some(0));
        assert_eq!(
            tracks.items[0].title.as_ref().map(|title| title.as_str()),
            Some("Orbit")
        );

        tracks.next = None;
        tracks.reopen(now + Duration::from_secs(30));
        assert_eq!(tracks.next, None);

        tracks.reopen(now + TRACK_FRESHNESS);
        assert!(tracks.items.is_empty());
        assert_eq!(tracks.next, Some(0));
    }

    #[test]
    fn replacing_the_first_page_rebuilds_search_results() {
        let mut tracks = PlaylistTracks::default();
        let mut search = Search::default();
        search.query = "orbit".into();
        let (items, next) = spotify::demo_items(0);
        tracks.store_page(0, items, next, Some(&mut search));
        assert_eq!(search.results, [0]);

        let (items, _) = spotify::demo_items(2);
        tracks.store_page(0, items, None, Some(&mut search));
        assert!(search.results.is_empty());
        assert_eq!(tracks.items.len(), 2);
    }
}

#[test]
fn liked_status_requires_a_matching_track_uri() {
    let (items, next) = spotify::demo_items(0);
    let mut tracks = PlaylistTracks::default();
    tracks.store_page(0, items, next, None);
    let track = |id| Track::try_from(serde_json::json!({"uri":id})).expect("track");
    assert!(tracks.contains(&track("spotify:track:Orbit")));
    assert!(!tracks.contains(&track("spotify:track:Other")));
    assert!(!tracks.contains(&Track::default()));
}
