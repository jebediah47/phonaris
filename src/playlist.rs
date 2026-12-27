use super::*;
use gpui::{
    Div, FontWeight, Pixels, Point, ScrollStrategy, Stateful, UniformListScrollHandle, uniform_list,
};
use interface::{col, row, text};
use spotify::PlaylistItem;

mod search;
use search::Search;
pub use search::SearchAction;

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

    fn uri(&self) -> Option<&soloist::SpotifyUri> {
        self.track().and_then(Track::uri)
    }
}

pub struct PlaylistView {
    source: Source,
    home_cursor: usize,
    home_index: usize,
    home_scroll: Point<Pixels>,
    items: Vec<PlaylistItem>,
    next: Option<usize>,
    loading: Option<gpui::Task<()>>,
    error: Option<&'static str>,
    playback_error: Option<&'static str>,
    pub(crate) focused_track: Option<usize>,
    list: UniformListScrollHandle,
    search: Search,
}

impl PlaylistView {
    fn len(&self) -> usize {
        if self.search.active() {
            self.search.results.len()
        } else {
            self.items.len()
        }
    }

    fn source_index(&self, row: usize) -> Option<usize> {
        if self.search.active() {
            self.search.results.get(row).copied()
        } else {
            (row < self.items.len()).then_some(row)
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
            items: Vec::new(),
            next: Some(0),
            loading: None,
            error: None,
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
        let Some(view) = &mut self.playlist_view else {
            return;
        };
        let Some(mut offset) = view.next.filter(|_| view.loading.is_none()) else {
            return;
        };
        if !self.library.linked {
            view.error = Some("Link your Spotify library to browse tracks.");
            return;
        }
        let playlist = view.source.uri().cloned();
        view.error = None;
        let demo = std::env::var_os("PHONARIS_DEMO").is_some();
        let cached = self.library.access.clone();
        view.loading = Some(cx.spawn(async move |owner, cx| {
            let result = async {
                let tokens = if demo {
                    None
                } else {
                    Some(library::access(cached, cx).await?)
                };
                loop {
                    let (items, next) = match (&tokens, &playlist) {
                        (Some(tokens), Some(playlist)) => {
                            spotify::playlist_items(&tokens.access, playlist, offset).await?
                        }
                        (Some(tokens), None) => {
                            spotify::liked_items(&tokens.access, offset).await?
                        }
                        (None, _) => spotify::demo_items(offset),
                    };
                    if owner
                        .update(cx, |p, cx| {
                            if let Some(view) = &mut p.playlist_view {
                                view.search.extend(view.items.len(), &items);
                                view.items.extend(items);
                                view.next = next;
                            }
                            cx.notify();
                        })
                        .is_err()
                    {
                        return Ok(());
                    }
                    let Some(next) = next else { break };
                    offset = next;
                }
                Ok(())
            }
            .await;
            let _ = owner.update(cx, |p, cx| {
                if let Some(view) = &mut p.playlist_view {
                    view.error = result.err();
                    view.loading = None;
                }
                cx.notify();
            });
        }));
    }

    pub fn play_liked_songs(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &self.playlist_view
            && matches!(view.source, Source::LikedSongs)
            && let Some(index) = view.items.iter().position(|item| item.uri.is_some())
        {
            self.play_playlist_item(index, cx);
        }
    }

    fn play_playlist_item(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.progress.is_some() {
            return;
        }
        let Some(view) = &mut self.playlist_view else {
            return;
        };
        let playlist = view.source.uri().cloned();
        let Some(item) = view.items.get(index) else {
            return;
        };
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
            spotify::liked_playback_queue(&view.items[index..])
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
                            if let Some(view) = &mut p.playlist_view {
                                view.playback_error = Some(error);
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
        let len = view.len();
        if let Some(index) = view.focused_track {
            let next = match key {
                "up" | "left" => index.checked_sub(1),
                "down" | "right" | "tab" => (index + 1 < len).then_some(index + 1),
                "return" | "enter" | "select" => {
                    if let Some(source) = view.source_index(index) {
                        self.play_playlist_item(source, cx);
                    }
                    return true;
                }
                _ => return false,
            };
            view.focused_track = next;
            if let Some(next) = next {
                view.scroll_handle()
                    .scroll_to_item(next, ScrollStrategy::Nearest);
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
        let theme = self.theme;
        let zoom = (width / 1152.).min(height / 648.).max(1.);
        let owner = cx.weak_entity();
        let list_id = if view.search.active() {
            "playlist-search-results"
        } else {
            "playlist-tracks"
        };
        let list = uniform_list(list_id, view.len(), move |range, _, app| {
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
        let status = view.playback_error.or(view.error).or_else(|| {
            if self.playlist_playback.is_some() {
                Some("Starting track…")
            } else if view.loading.is_some() {
                Some("Loading playlist tracks…")
            } else if !view.search.active() && view.items.is_empty() {
                Some(if matches!(view.source, Source::LikedSongs) {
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
            .when(
                matches!(view.source, Source::LikedSongs) && self.library.linked,
                |d| {
                    let available = view.items.iter().any(|item| item.uri.is_some());
                    d.child(
                        self.button("Play liked songs", Choice::PlayLikedSongs, cx)
                            .when(!available, |button| button.opacity(0.55).cursor_default()),
                    )
                },
            )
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
                view.error.is_some() && view.next.is_some() && self.library.linked,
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
                    view.search.active() && view.len() == 0 && view.next.is_none(),
                    |d| d.child(text(16.).child("No tracks match your search.")),
                )
                .when(view.len() != 0, |d| {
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
        let Some(source) = view.source_index(index) else {
            return div().id(("playlist-track", index));
        };
        let item = &view.items[source];
        let style = self.theme.style();
        let label = |value: Option<&str>, fallback| value.unwrap_or(fallback).to_owned();
        row()
            .id(("playlist-track", item.position))
            .h(px(72. * zoom))
            .w_full()
            .gap_3()
            .px_2()
            .border_b_1()
            .border_color(rgb(self.theme.divider()))
            .when(
                self.keyboard_focus && view.focused_track == Some(index),
                |d| d.bg(rgb(self.theme.selection())),
            )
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
            .when(item.uri.is_some(), |d| {
                d.cursor_pointer()
                    .hover(|d| d.bg(rgb(self.theme.selection())))
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |p, cx| p.play_playlist_item(source, cx));
                    })
            })
    }
}
