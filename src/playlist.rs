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
use search::Search;
pub use search::SearchAction;

const TRACK_FRESHNESS: Duration = Duration::from_secs(5 * 60);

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
        if self.playlist_view.is_some() {
            self.close_playlist();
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
                                    needs_refresh.then_some(0),
                                    search,
                                );
                                tracks.first_page_loaded = Instant::now().checked_sub(age);
                                tracks.cached_complete = Some(snapshot.complete);
                                if visible {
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
                    let (mut items, next) = match (&tokens, &playlist) {
                        (Some(tokens), Some(playlist)) => {
                            spotify::playlist_items(&tokens.access, playlist, offset).await?
                        }
                        (Some(tokens), None) => {
                            spotify::liked_items(&tokens.access, offset).await?
                        }
                        (None, _) => spotify::demo_items(offset),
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
                            if visible {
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
        let tracks = if view.liked_songs() {
            &self.library.liked_songs
        } else {
            &view.tracks
        };
        let playlist = view.source.uri().cloned();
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
        if std::env::var_os("PHONARIS_DEMO").is_some() {
            let control = Control::QueueItem(uri);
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
            .filter(|name| state.active_device.as_ref() == Some(name))
            .cloned()
        else {
            view.playback_error = Some(
                "Select the Phonaris receiver shown in Connection in Spotify Connect before choosing a track.",
            );
            cx.notify();
            return;
        };
        let position = item.position;
        let liked_tracks = if playlist.is_none() {
            spotify::liked_playback_queue(&tracks.items[index..])
        } else {
            Vec::new()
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
                if let Some(playlist) = &playlist {
                    spotify::start_playlist_item(&tokens.access, &device, playlist, position, &uri, receiver_still_active).await
                } else {
                    spotify::start_liked_songs(&tokens.access, &device, &liked_tracks, receiver_still_active).await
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
                        Ok(()) => {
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
        if let Some(index) = view.focused_track {
            let next = match key {
                "up" | "left" => index.checked_sub(1),
                "down" | "right" | "tab" => (index + 1 < len).then_some(index + 1),
                "return" | "enter" | "select" => {
                    if let Some(source) = view.source_index(index, tracks) {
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
                    let height = window.pixel_snap(window.rem_size() * 4.5);
                    let top = height * next;
                    let bottom = top + height;
                    let y = handle.offset().y.min(-bottom + size.item.height).max(-top);
                    self.motion.scroll_to(handle, y, height);
                } else {
                    drop(state);
                    list.scroll_to_item(next, ScrollStrategy::Nearest);
                }
            } else {
                self.cursor = if matches!(key, "up" | "left") {
                    count.saturating_sub(1)
                } else {
                    0
                };
                if let Some((_, anchor)) = self.choices.borrow().get(self.cursor) {
                    anchor.scroll_to(window, cx);
                }
            }
            return true;
        }
        if len != 0 && self.cursor + 1 == count && matches!(key, "down" | "right" | "tab") {
            view.focused_track = Some(0);
            view.scroll_handle()
                .scroll_to_item(0, ScrollStrategy::Nearest);
            self.scroll.scroll_to_bottom();
            return true;
        }
        false
    }

    pub fn playlist_page(&self, width: f32, height: f32, cx: &mut Context<Self>) -> Div {
        let Some(view) = &self.playlist_view else {
            return div();
        };
        let tracks = view.tracks(&self.library);
        let len = view.len(tracks);
        let theme = self.theme;
        let zoom = (width / 1152.).min(height / 648.).max(1.);
        let owner = cx.weak_entity();
        let list_id = if view.search.active() {
            "playlist-search-results"
        } else {
            "playlist-tracks"
        };
        let list = uniform_list(list_id, len, move |range, _, app| {
            let Some(entity) = owner.upgrade() else {
                return Vec::new();
            };
            let player = entity.read(app);
            range
                .map(|index| player.playlist_row(index, zoom, owner.clone()))
                .collect()
        })
        .track_scroll(view.scroll_handle())
        .size_full();
        let heading = match view.source.track() {
            Some(playlist) => playlist
                .title
                .as_ref()
                .map_or("Playlist", |name| name.as_str()),
            None => "Liked Songs",
        };
        let status = view.playback_error.or(tracks.error).or_else(|| {
            if self.playlist_playback.is_some() {
                Some("Starting track…")
            } else if tracks.loading.is_some() && tracks.cached_complete.is_some() {
                Some(if view.liked_songs() {
                    "Refreshing liked songs…"
                } else {
                    "Refreshing playlist tracks…"
                })
            } else if tracks.loading.is_some() {
                Some(if !view.liked_songs() {
                    "Loading playlist tracks…"
                } else if tracks.items.is_empty() {
                    "Loading liked songs…"
                } else {
                    "Loading more liked songs…"
                })
            } else if !view.search.active() && tracks.items.is_empty() {
                Some(if view.liked_songs() {
                    "You haven’t liked any songs yet."
                } else {
                    "This playlist is empty."
                })
            } else {
                None
            }
        });
        let controls = row()
            .gap_3()
            .flex_wrap()
            .child(self.button("←  Home", Choice::Back, cx))
            .when_some(view.source.track().and_then(Track::play), |d, play| {
                d.child(self.button("Play playlist", Choice::Play(play), cx))
            })
            .when(view.liked_songs() && self.library.linked, |d| {
                let available = tracks.items.iter().any(|item| item.uri.is_some());
                d.child(
                    self.button("Play liked songs", Choice::PlayLikedSongs, cx)
                        .when(!available, |button| button.opacity(0.55).cursor_default()),
                )
            })
            .when(view.search.editing, |d| {
                d.child(self.button("Done", Choice::PlaylistSearch(SearchAction::Done), cx))
            })
            .when(!view.search.editing, |d| {
                d.child(self.button("Search", Choice::PlaylistSearch(SearchAction::Edit), cx))
            })
            .when(view.search.editing || !view.search.query.is_empty(), |d| {
                d.child(self.button(
                    "Clear search",
                    Choice::PlaylistSearch(SearchAction::Clear),
                    cx,
                ))
            })
            .when(
                tracks.error.is_some() && tracks.next.is_some() && self.library.linked,
                |d| d.child(self.button("Retry", Choice::RetryPlaylist, cx)),
            )
            .when(!self.library.linked, |d| {
                d.child(self.button("Link library", Choice::Go(Page::Library), cx))
            });
        self.theme.base().size_full().child(
            col()
                .id("playlist-surface")
                .size_full()
                .overflow_y_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&self.scroll)
                .px(px((width * 0.055).max(12.)))
                .py_3()
                .gap_2()
                .child(controls)
                .child(div().truncate().child(theme.heading(
                    heading,
                    width * 0.85,
                    (width * 0.04).clamp(23., 54.),
                )))
                .when(view.search.editing || view.search.active(), |d| {
                    d.child(self.playlist_search_field(&view.search))
                })
                .when(view.search.editing && self.on_screen_keyboard, |d| {
                    d.child(self.playlist_keyboard(width, cx))
                })
                .when_some(status, |d, status| d.child(text(16.).child(status)))
                .when(
                    view.search.active() && len == 0 && tracks.next.is_none(),
                    |d| d.child(text(16.).child("No tracks match your search.")),
                )
                .when(len != 0, |d| {
                    d.child(
                        div()
                            .w_full()
                            .h(px((height * 0.66).max(76.)))
                            .flex_none()
                            .overflow_hidden()
                            .child(list),
                    )
                }),
        )
    }

    fn playlist_row(
        &self,
        index: usize,
        zoom: f32,
        owner: gpui::WeakEntity<Self>,
    ) -> Stateful<Div> {
        let Some(view) = &self.playlist_view else {
            return div().id(("playlist-track", index));
        };
        let tracks = view.tracks(&self.library);
        let Some(source) = view.source_index(index, tracks) else {
            return div().id(("playlist-track", index));
        };
        let item = &tracks.items[source];
        let style = self.theme.style();
        let label = |value: Option<&str>, fallback| value.unwrap_or(fallback).to_owned();
        let row_id = item
            .uri
            .as_ref()
            .map_or("playlist-track", |uri| uri.as_str());
        row()
            .id((gpui::SharedString::from(row_id), item.position))
            .h(gpui::rems(4.5))
            .w_full()
            .gap_3()
            .px_2()
            .border_b_1()
            .border_color(rgb(self.theme.divider()))
            .bg(rgb(self.theme.selection()).opacity(self.motion.highlight(Focus::Track(index))))
            .child(
                text(17.)
                    .w(px(42.))
                    .flex_shrink_0()
                    .text_color(rgb(style.secondary))
                    .child((item.position + 1).to_string()),
            )
            .child(self.cover(item.cover.as_ref(), 48. * zoom, owner.clone()))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        text(21.)
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(label(
                                item.title.as_deref().map(String::as_str),
                                if item.uri.is_some() {
                                    "Untitled track"
                                } else {
                                    "Unavailable track"
                                },
                            )),
                    )
                    .child(
                        text(17.)
                            .truncate()
                            .text_color(rgb(style.secondary))
                            .child(label(
                                item.artist.as_deref().map(String::as_str),
                                "Unknown artist",
                            )),
                    ),
            )
            .child(
                text(17.)
                    .w(gpui::relative(0.27))
                    .truncate()
                    .text_color(rgb(style.secondary))
                    .child(label(
                        item.album.as_deref().map(String::as_str),
                        "Unknown album",
                    )),
            )
            .when_some(item.uri.clone(), |d, uri| {
                d.cursor_pointer()
                    .hover(|d| d.bg(rgb(self.theme.selection())))
                    .on_click(move |_, _, cx| {
                        let _ =
                            owner.update(cx, |p, cx| p.play_playlist_item(source, Some(&uri), cx));
                    })
            })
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
