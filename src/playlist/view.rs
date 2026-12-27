use super::*;
use gpui::{
    Animation, AnimationExt, ObjectFit, StyledImage, TimedTransformation, Transformation,
    linear_color_stop, linear_gradient, point, rems, svg,
};
use scrollbar::{GUTTER, scrollbar};
use theme::Theme::{Contemporary, Millennium, Vintage};

const SEARCH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><circle cx="10" cy="10" r="7"/><path d="M15 15L21 21"/></svg>"#;
const SHUFFLE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h2c5 0 8 12 13 12h3m-3-3 3 3-3 3M3 18h2c2 0 3-1 5-4m4-5c2-3 3-3 5-3h2m-3-3 3 3-3 3"/></svg>"#;

fn artwork_tint(bytes: &[u8]) -> Option<gpui::Rgba> {
    let [mut r, mut g, mut b, mut count] = [0u32; 4];
    // A prime sample count avoids repeatedly hitting the same column of square artwork.
    let pixels = bytes.as_chunks::<4>().0;
    for pixel in pixels.iter().step_by((pixels.len() / 67).max(1)) {
        if pixel[3] > 128 {
            r += u32::from(pixel[2]);
            g += u32::from(pixel[1]);
            b += u32::from(pixel[0]);
            count += 1;
        }
    }
    (count > 0).then(|| rgb(((r / count) << 16) | ((g / count) << 8) | (b / count)))
}

fn summary(tracks: &PlaylistTracks) -> String {
    let count = tracks.items.len();
    let unit = if count == 1 { "track" } else { "tracks" };
    if tracks.next.is_some() && tracks.cached_complete != Some(true) {
        return if count == 0 {
            String::new()
        } else {
            format!("{count} {unit} loaded")
        };
    }
    let Some(ms) = tracks.total_ms.filter(|ms| *ms != 0) else {
        return format!("{count} {unit}");
    };
    let minutes = ms / 60000;
    let length = match minutes {
        0 => format!("{} sec", ms / 1000),
        1..60 => format!("{minutes} min"),
        _ => format!("{} hr {} min", minutes / 60, minutes % 60),
    };
    format!("{count} {unit}  ·  {length}")
}

fn equalizer(color: u32, zoom: f32, playing: bool) -> Div {
    const BAR: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="3" height="18"><rect width="3" height="18" rx="1"/></svg>"#;
    let pose = |height| {
        Transformation::scale(size(1., height))
            .with_translation(point(px(0.), px(9. * zoom * (1. - height))))
    };
    row()
        .gap(px(2. * zoom))
        .children(
            [(680, 0.45, 0.9), (510, 1., 0.35), (840, 0.65, 0.2)].map(|(ms, from, to)| {
                svg()
                    .data(BAR)
                    .w(px(3. * zoom))
                    .h(px(18. * zoom))
                    .text_color(rgb(color))
                    .when(!playing, |bar| bar.with_transformation(pose(from)))
                    .when(playing, |bar| {
                        bar.with_timed_transformation(
                            TimedTransformation::new(Duration::from_millis(ms))
                                .from(pose(from))
                                .to(pose(to))
                                .alternate()
                                .with_easing(gpui::Easing::EaseInOut)
                                .with_max_fps(24.),
                        )
                    })
            }),
        )
}

impl Player {
    pub fn playlist_page(&self, width: f32, height: f32, cx: &mut Context<Self>) -> Div {
        let Some(view) = &self.playlist_view else {
            return div();
        };
        let tracks = view.tracks(&self.library);
        let len = view.len(tracks);
        let theme = self.theme;
        let zoom = (width / 1152.).min(height / 648.).max(1.);
        let style = theme.style();
        let sidebar = (width * 0.285).min(360. * zoom);

        let cover = view.source.track().and_then(Track::thumbnail);
        let tint = cover
            .and_then(|url| self.covers.get(url))
            .and_then(artwork::Cover::image)
            .and_then(|image| image.as_bytes(0))
            .and_then(artwork_tint)
            .unwrap_or(rgb(style.active));
        let owner = cx.weak_entity();
        let searching = view.search.editing || view.search.active();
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
            let mut now_playing = match &player.screen {
                Screen::Player(state) => Some(state.as_ref()),
                _ => None,
            };
            range
                .map(|index| player.playlist_row(index, zoom, owner.clone(), &mut now_playing))
                .collect()
        })
        .track_scroll(view.scroll_handle())
        .when(!searching, |d| d.pr(px(GUTTER)))
        .size_full();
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

        let panel = self.playlist_panel(view, sidebar, height, zoom, cx);
        let header = self.track_header(&view.search, len, cx);
        let content = col()
            .h_full()
            .flex_1()
            .min_w_0()
            .child(header)
            .when(view.search.editing && self.on_screen_keyboard, |d| {
                d.child(self.playlist_keyboard(width, cx).my_2())
            })
            .when_some(status, |d, status| {
                d.child(
                    row()
                        .gap_2()
                        .my_1()
                        .child(
                            text(15.)
                                .flex_1()
                                .text_color(rgb(style.secondary))
                                .child(status),
                        )
                        .when(
                            tracks.error.is_some() && tracks.next.is_some() && self.library.linked,
                            |d| d.child(self.button("Retry", Choice::RetryPlaylist, cx)),
                        )
                        .when(!self.library.linked, |d| {
                            d.child(self.button("Link library", Choice::Go(Page::Library), cx))
                        }),
                )
            })
            .when(
                view.search.active() && len == 0 && tracks.next.is_none(),
                |d| d.child(text(16.).mt_4().child("No tracks match your search.")),
            )
            .when(len != 0, |d| {
                let handle = &view.scroll_handle().0.borrow().base_handle;
                d.child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(list)
                        .when(!searching, |d| {
                            d.child(scrollbar(list_id, handle, rgb(style.text)))
                        }),
                )
            });
        theme
            .base()
            .size_full()
            .relative()
            .when(theme != Millennium, |d| {
                d.child(
                    theme
                        .panel()
                        .absolute()
                        .size_full()
                        .object_fit(ObjectFit::Fill)
                        .opacity(0.32),
                )
            })
            .child(
                row()
                    .relative()
                    .size_full()
                    .bg(linear_gradient(
                        115.,
                        linear_color_stop(tint.opacity(0.23), 0.),
                        linear_color_stop(tint.opacity(0.), 0.62),
                    ))
                    .px(px(width * 0.047))
                    .py(rems(1.25))
                    .gap(px(width * 0.052))
                    .child(panel)
                    .child(content),
            )
    }

    fn playlist_panel(
        &self,
        view: &PlaylistView,
        sidebar: f32,
        height: f32,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let tracks = view.tracks(&self.library);
        let theme = self.theme;
        let style = theme.style();
        let cover = view.source.track().and_then(Track::thumbnail);
        let heading = match view.source.track() {
            Some(playlist) => playlist
                .title
                .as_ref()
                .map_or("Playlist", |name| name.as_str()),
            None => "Liked Songs",
        };
        let long = heading.chars().count() > 14;
        let side = sidebar
            .min(height - if long { 283. } else { 253. } * zoom)
            .max(64.);
        let title_size = match (theme, long) {
            (Millennium, true) => 18.,
            (Millennium, false) => 22.,
            (_, true) => 23.,
            _ => 29.,
        };
        let home = self
            .target(Choice::Back, cx)
            .px_2()
            .gap_2()
            .child(text(21.).child("←"))
            .child(text(16.).font_weight(FontWeight::MEDIUM).child("Home"));
        let playable = tracks.items.iter().any(|item| item.uri.is_some());
        let play = view
            .source
            .track()
            .and_then(Track::play)
            .map(Choice::Play)
            .unwrap_or(Choice::PlayLikedSongs);
        let key_face = |top, bottom| {
            linear_gradient(
                180.,
                linear_color_stop(rgb(top), 0.),
                linear_color_stop(rgb(bottom), 1.),
            )
        };
        let actions = row()
            .w_full()
            .gap_2()
            .mt_4()
            .child(
                self.target(play, cx)
                    .flex_1()
                    .h(rems(2.85))
                    .gap_2()
                    .rounded_md()
                    .bg(rgb(style.active))
                    .text_color(rgb(style.surface))
                    .when(theme == Vintage, |d| {
                        d.shadow_md()
                            .bg(key_face(0xb6451f, 0x84270d))
                            .text_color(rgb(0xfff1cc))
                    })
                    .when(view.liked_songs() && !playable, |d| {
                        d.opacity(0.5).cursor_default()
                    })
                    .child(
                        svg()
                            .data(include_bytes!("../../assets/contemporary-play.svg"))
                            .size(rems(1.15))
                            .text_color(rgb(if theme == Vintage {
                                0xfff1cc
                            } else {
                                style.surface
                            })),
                    )
                    .child(
                        theme
                            .label("Play")
                            .when(theme == Contemporary, |d| d.font_family("Archivo"))
                            .text_size(rems(1.)),
                    ),
            )
            .child(
                self.target(Choice::ShufflePlaylist, cx)
                    .flex_1()
                    .h(rems(2.85))
                    .gap_2()
                    .rounded_md()
                    .bg(rgb(style.text).opacity(0.08))
                    .when(theme == Vintage, |d| {
                        d.shadow_md().bg(key_face(0xfff9ea, 0xd5c4ad))
                    })
                    .when(theme == Millennium, |d| {
                        d.shadow_sm().bg(key_face(0x344452, 0x1d2b37))
                    })
                    .when(!playable, |d| d.opacity(0.45).cursor_default())
                    .child(
                        svg()
                            .data(SHUFFLE)
                            .size(rems(1.12))
                            .text_color(rgb(style.text)),
                    )
                    .child(
                        theme
                            .label("Shuffle")
                            .when(theme == Contemporary, |d| d.font_family("Archivo"))
                            .when(theme == Vintage, |d| d.font_weight(FontWeight::MEDIUM))
                            .text_size(rems(if theme == Millennium { 0.75 } else { 0.95 })),
                    ),
            );
        let art = div()
            .relative()
            .size(px(side))
            .rounded_lg()
            .shadow_xl()
            .overflow_hidden()
            .when(view.liked_songs(), |d| {
                d.child(theme.liked_songs_cover(side))
            })
            .when(!view.liked_songs(), |d| {
                d.child(self.cover(cover, side, cx.weak_entity()))
            });
        col()
            .w(px(sidebar))
            .flex_none()
            .h_full()
            .child(row().h(rems(3.5)).flex_none().child(home))
            .child(
                col()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .child(art)
                    .child(
                        text(title_size)
                            .mt_4()
                            .w_full()
                            .text_center()
                            .text_ellipsis()
                            .line_clamp(2)
                            .font_family(if theme == Contemporary {
                                "Archivo"
                            } else {
                                style.title
                            })
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(heading.to_owned()),
                    )
                    .child(
                        text(15.)
                            .mt_1()
                            .text_color(rgb(style.secondary))
                            .child(summary(tracks)),
                    )
                    .child(actions),
            )
    }

    fn track_header(&self, search: &Search, len: usize, cx: &mut Context<Self>) -> Div {
        let style = self.theme.style();
        let editing = search.editing;
        row()
            .h(rems(3.5))
            .flex_none()
            .gap_2()
            .mb_1()
            .border_b_1()
            .border_color(rgb(self.theme.divider()).opacity(0.7))
            .when(!editing && !search.active(), |d| {
                d.child(
                    text(20.)
                        .when(self.theme == Contemporary, |d| d.font_family("Archivo"))
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Tracks"),
                )
            })
            .when(editing || search.active(), |d| {
                d.child(
                    self.playlist_search_field(search)
                        .min_w_0()
                        .flex_1()
                        .rounded_md()
                        .with_animation(
                            "playlist-search",
                            Animation::new(Duration::from_millis(160)),
                            |field, t| {
                                field
                                    .relative()
                                    .left(px(8. * (1. - t)))
                                    .opacity(0.5 + 0.5 * t)
                            },
                        ),
                )
            })
            .when(search.active(), |d| {
                d.child(
                    text(14.)
                        .text_color(rgb(style.secondary))
                        .child(len.to_string()),
                )
            })
            .child(
                self.target(
                    Choice::PlaylistSearch(if editing {
                        SearchAction::Done
                    } else {
                        SearchAction::Edit
                    }),
                    cx,
                )
                .gap_2()
                .px_3()
                .text_color(rgb(style.active))
                .when(!editing, |d| {
                    d.child(
                        svg()
                            .data(SEARCH)
                            .size(rems(1.18))
                            .text_color(rgb(style.active)),
                    )
                })
                .child(
                    text(16.)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if editing { "Done" } else { "Search" }),
                ),
            )
            .when(editing || search.active(), |d| {
                d.child(
                    self.target(Choice::PlaylistSearch(SearchAction::Clear), cx)
                        .px_1()
                        .child(text(15.).child("Clear")),
                )
            })
    }

    fn playlist_row(
        &self,
        index: usize,
        zoom: f32,
        owner: gpui::WeakEntity<Self>,
        now_playing: &mut Option<&Playback>,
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
        // The receiver identifies tracks by URI. Mark just the first visible match.
        let current = now_playing
            .take_if(|state| item.uri.is_some() && state.track.uri() == item.uri.as_ref())
            .map(|state| state.status == PlaybackStatus::Playing);
        let focus = self.motion.highlight(Focus::Track(index));
        let color = if current.is_some() {
            style.active
        } else {
            style.text
        };
        let digital = self.theme == Millennium;
        row()
            .id((gpui::SharedString::from(row_id), item.position))
            .h(rems(ROW_HEIGHT))
            .w_full()
            .gap_3()
            .px_2()
            .rounded_md()
            .border_2()
            .border_color(rgb(style.active).opacity(focus))
            .bg(
                rgb(self.theme.selection()).opacity(focus.max(if current.is_some() {
                    0.48
                } else {
                    0.
                })),
            )
            .when(item.uri.is_none(), |d| d.opacity(0.55))
            .child(
                row()
                    .w(rems(2.1))
                    .flex_none()
                    .justify_center()
                    .when_some(current, |d, playing| {
                        d.child(equalizer(
                            style.active,
                            zoom,
                            playing && self.window_visible,
                        ))
                    })
                    .when(current.is_none(), |d| {
                        d.child(
                            text(if item.position >= 999 { 12. } else { 15. })
                                .font_family(style.clock)
                                .text_color(rgb(style.secondary))
                                .child((item.position + 1).to_string()),
                        )
                    }),
            )
            .child(
                self.cover(item.cover.as_ref(), 44. * zoom, owner.clone())
                    .rounded_sm()
                    .overflow_hidden(),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        text(if digital { 16. } else { 18. })
                            .when(self.theme == Contemporary, |d| d.font_family("Archivo"))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(color))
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
                        text(if digital { 13. } else { 15. })
                            .when(self.theme == Vintage, |d| d.font_family(style.controls))
                            .truncate()
                            .text_color(rgb(style.secondary))
                            .child(label(
                                item.artist.as_deref().map(String::as_str),
                                "Unknown artist",
                            )),
                    ),
            )
            .child(
                text(16.)
                    .font_family(style.clock)
                    .text_color(rgb(style.secondary))
                    .text_right()
                    .flex_none()
                    .child(display::time(
                        item.duration_ms.map(soloist::DurationMs::into_inner),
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
    fn duration_requires_complete_data_and_survives_a_refresh() {
        let mut tracks = PlaylistTracks::default();
        let (items, next) = spotify::demo_items(0);
        tracks.store_page(0, items, next, None);
        assert_eq!(summary(&tracks), "2 tracks loaded");
        let (mut items, _) = spotify::demo_items(2);
        tracks.store_page(2, items.clone(), None, None);
        tracks.cached_complete = Some(true);
        tracks.reopen(Instant::now() + TRACK_FRESHNESS);
        assert_eq!(tracks.next, Some(0));
        assert_eq!(summary(&tracks), "4 tracks  ·  24 min");
        items[0].duration_ms = None;
        tracks.store_page(0, items, None, None);
        assert_eq!(summary(&tracks), "2 tracks");
    }

    #[test]
    fn tint_samples_beyond_the_left_edge_and_ignores_transparency() {
        let mut pixels = [0, 0, 255, 255].repeat(64 * 64);
        for row in pixels.as_chunks_mut::<256>().0 {
            row[3] = 0;
        }
        assert_eq!(artwork_tint(&pixels), Some(rgb(0xff0000)));
        assert_eq!(artwork_tint(&[12, 34, 56, 0]), None);
    }
}
