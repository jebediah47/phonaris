use super::*;
use display::{clock, time};
use gpui::{Animation, AnimationExt, ClickEvent, Div, ObjectFit, StyledImage, relative, rems};
use interface::{Page::*, col, row, text};
use soloist::{DurationMs, PositionMs};
use theme::{Theme::*, artwork, photo};

fn sized_text(size: f32) -> Div {
    div().text_size(px(size)).line_height(px(size * 1.35))
}

fn duration(s: &Playback) -> Option<u64> {
    s.track.duration_ms.map(DurationMs::into_inner)
}
fn elapsed(s: &Playback) -> Option<u64> {
    s.elapsed_ms().map(PositionMs::into_inner)
}
fn title(t: &Track) -> String {
    t.title
        .as_ref()
        .map_or_else(|| "No track selected".into(), ToString::to_string)
}
fn artist(t: &Track) -> String {
    t.artist
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_default()
}
fn cover_visible(
    tile: Bounds<gpui::Pixels>,
    mask: Bounds<gpui::Pixels>,
    viewport: Bounds<gpui::Pixels>,
) -> bool {
    !tile.intersect(&mask).intersect(&viewport).is_empty()
}

fn calendar_bank(current: usize, total: usize) -> (std::ops::Range<usize>, usize) {
    let columns = if total >= 1000 { 5 } else { 10 };
    let capacity = 2 * columns;
    let start = current / capacity * capacity;
    (start..start.saturating_add(capacity).min(total), columns)
}

fn track_counter(index: usize, total: usize) -> String {
    if total >= 1000 {
        format!("{} / {total}", index + 1)
    } else {
        format!("{:02}  /  {total:02}", index + 1)
    }
}

fn when_visible(action: impl FnOnce(&mut App) + 'static) -> gpui::Canvas<()> {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            if window.is_visible()
                && cover_visible(
                    bounds,
                    window.content_mask().bounds,
                    window.visual_viewport_bounds(),
                )
            {
                action(cx);
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

impl Player {
    pub fn cover(&self, url: Option<&CoverUrl>, side: f32, owner: gpui::WeakEntity<Self>) -> Div {
        self.cover_tile(url, side, owner, None)
    }

    fn cover_tile(
        &self,
        url: Option<&CoverUrl>,
        side: f32,
        owner: gpui::WeakEntity<Self>,
        previous: Option<&Arc<gpui::RenderImage>>,
    ) -> Div {
        let cover = url.and_then(|url| self.covers.get(url));
        let tile = div().relative().size(px(side)).flex_shrink_0();
        let tile = match (cover.and_then(artwork::Cover::image), previous) {
            (Some(img), previous) => {
                let previous = previous.cloned();
                let duration = if previous.is_some() { 300 } else { 250 };
                tile.child(
                    div()
                        .size_full()
                        .child(
                            gpui::img(img.clone())
                                .size_full()
                                .object_fit(ObjectFit::Cover),
                        )
                        .with_animation(
                            ("artwork", img.id.0),
                            Animation::new(Duration::from_millis(duration))
                                .with_easing(gpui::ease_in_out),
                            move |tile, t| match &previous {
                                Some(image) if t < 1. => tile.child(
                                    gpui::img(image.clone())
                                        .absolute()
                                        .inset_0()
                                        .size_full()
                                        .object_fit(ObjectFit::Cover)
                                        .opacity(1. - t),
                                ),
                                _ => tile.opacity(0.55 + 0.45 * t),
                            },
                        ),
                )
            }
            (None, Some(image)) => tile.child(
                gpui::img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            ),
            (None, None) => {
                let record = photo!("record").size_full().object_fit(ObjectFit::Cover);
                if matches!(cover, Some(artwork::Cover::Loading)) && self.window_visible {
                    tile.child(record.with_animation(
                        "loading-artwork",
                        Animation::new(Duration::from_millis(950)).with_max_fps(24.),
                        |art, t| art.opacity(1. - 0.25 * gpui::bounce(gpui::ease_in_out)(t)),
                    ))
                } else {
                    tile.child(record)
                }
            }
        };
        let Some(url) = url.filter(|_| !self.clearing).cloned() else {
            return tile;
        };
        let visible = self.visible_covers.clone();
        let needs_cover = cover.is_none();
        tile.child(when_visible(move |cx| {
            visible.borrow_mut().insert(url.clone());
            if needs_cover {
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |p, cx| p.request_cover(url, cx));
                });
            }
        }))
    }
    fn album(&self, state: &Playback, side: f32, cx: &Context<Self>) -> Div {
        let previous = self
            .motion
            .previous_cover
            .as_ref()
            .and_then(|url| self.covers.get(url))
            .and_then(artwork::Cover::image);
        self.cover_tile(state.track.cover.as_ref(), side, cx.weak_entity(), previous)
    }

    fn metadata_entry(&self, line: Div) -> Div {
        let fade = self.motion.track_fade;
        match self.theme {
            Contemporary => line.relative().top(px(7. * fade)).opacity(1. - 0.85 * fade),
            Vintage => line.opacity(1. - 0.65 * fade),
            Millennium => line.opacity(1. - 0.2 * (fade * 4.).ceil()),
        }
    }

    fn dial(&self, s: &Playback, side: f32, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let ms = duration(s);
        let ring = self.progress_view(s, Layout::Ring, side, cx);
        let origin = self.bar.read(cx).center.clone();
        row()
            .id("dial")
            .relative()
            .justify_center()
            .size(px(side))
            .flex_shrink_0()
            .child(div().absolute().size_full().child(ring))
            .child(self.album(s, side * 0.62, cx))
            .child(
                row()
                    .absolute()
                    .bottom(px(side * 0.025))
                    .gap_2()
                    .font_family("Saira")
                    .child(
                        sized_text(side * 0.06)
                            .text_color(rgb(0x96d9bd))
                            .child(time(elapsed(s))),
                    )
                    .child(
                        sized_text(side * 0.043)
                            .text_color(rgb(0xb7c0bd))
                            .child(format!("/  {}", time(ms))),
                    ),
            )
            .when_some(ms, |d, ms| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |p, e: &ClickEvent, _, cx| {
                        let delta = e.position() - origin.get();
                        let a = (f32::from(delta.y).atan2(f32::from(delta.x)).to_degrees() - 120.)
                            .rem_euclid(360.);
                        if a <= 300. && f32::from(delta.x).hypot(f32::from(delta.y)) > side * 0.4 {
                            p.request(
                                Action::Control(Control::Seek(PositionMs::new(
                                    (ms as f32 * a / 300.) as u64,
                                ))),
                                cx,
                            );
                        }
                    }))
            })
    }

    fn keys(&self, s: &Playback, unit: f32, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let modern = t == Contemporary;
        let middle = Self::toggle(s);
        let ink = if modern { Vintage } else { t };
        let mut keys = row().gap_1();
        for (c, icon) in [
            (Control::Previous, t.previous()),
            (
                middle.clone(),
                if matches!(middle, Control::Play) {
                    ink.play()
                } else {
                    ink.pause()
                },
            ),
            (Control::Next, t.next()),
        ] {
            let center = matches!(c, Control::Play | Control::Pause);
            let key = match t {
                Contemporary => None,
                Vintage if center && matches!(c, Control::Pause) => {
                    Some(artwork!("vintage-pressed"))
                }
                Vintage => Some(artwork!("vintage-key")),
                Millennium => Some(artwork!("millennium-key")),
            };
            let depth = self.motion.depth(self.choices.borrow().len());
            keys = keys.child(
                self.target(Choice::Request(Action::Control(c)), cx)
                    .relative()
                    .w(px(unit * if modern { 1. } else { 1.52 }))
                    .h(px(unit))
                    .when(modern, |d| d.rounded_full())
                    .when(modern && center, |d| d.bg(rgb(0x96d9bd)))
                    .when_some(key, |d, key| {
                        d.child(
                            key.absolute()
                                .inset_0()
                                .size_full()
                                .object_fit(ObjectFit::Fill),
                        )
                    })
                    .when(t == Vintage && depth > 0., |key| {
                        key.top(px(3. * depth)).child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded_sm()
                                .bg(rgb(0xffb345).opacity(0.28 * depth)),
                        )
                    })
                    .when(t == Millennium && depth > 0., |key| {
                        key.child(
                            div()
                                .absolute()
                                .inset_0()
                                .bg(rgb(0x91dcff).opacity(0.25 * depth)),
                        )
                    })
                    .child(icon.size(px(unit * 0.45))),
            );
        }
        keys
    }

    fn liked_indicator(&self, track: &Track, side: f32) -> Option<gpui::Img> {
        self.library
            .now
            .liked
            .unwrap_or_else(|| self.library.liked_songs.contains(track))
            .then(|| self.theme.liked_indicator().size(px(side)).flex_none())
    }

    pub fn receiver(&self, s: &Playback, w: f32, h: f32, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let vintage = t == Vintage;
        let u = (w / 1920.).min(h / 1080.);
        let unit = (108. * u).max(46.);
        let bg = t.panel();
        let root = t
            .base()
            .relative()
            .size_full()
            .child(bg.absolute().size_full().object_fit(ObjectFit::Fill));
        let position = self.library.now.position;
        let index = position.map_or_else(
            || "—".to_owned(),
            |(index, total)| track_counter(index, total),
        );
        let name = self.message.clone().unwrap_or_else(|| title(&s.track));
        if self.queue_focus.is_some() {
            let zoom = (w / 1152.).min(h / 648.).max(1.);
            let available = if t == Contemporary {
                h - 100. * zoom
            } else {
                h * 0.65 - 72. * zoom
            };
            let row_height = 48. * zoom;
            let count = (available / row_height).floor() as usize;
            let list = col()
                .flex_1()
                .min_w_0()
                .gap_3()
                .child(
                    row()
                        .justify_between()
                        .child(t.heading("Queue", w * 0.21, 76. * u))
                        .child(
                            t.label(&format!("{} tracks", s.queue.len() + 1))
                                .text_size(rems(0.875)),
                        )
                        .child(
                            self.target(Choice::Queue, cx)
                                .px_2()
                                .child(text(15.).child("Close  ×")),
                        ),
                )
                .child(
                    div()
                        .h(px(count.min(s.queue.len() + 1) as f32 * row_height))
                        .child(self.queue(s, cx)),
                );
            let album_art = col()
                .items_center()
                .justify_center()
                .w(relative(0.37))
                .gap_2()
                .when(vintage, |d| {
                    d.child(t.logo().w(px(w * 0.17)).h(px(w * 0.031)))
                })
                .when(t == Contemporary, |d| {
                    d.child(self.dial(s, (w * 0.32).min(h * 0.53), cx))
                })
                .when(t != Contemporary, |d| {
                    d.child(self.album(s, (w * 0.24).min(h * 0.40), cx))
                })
                .child(
                    self.metadata_entry(
                        t.heading(&name, w * 0.28, 56. * u)
                            .max_w_full()
                            .truncate()
                            .text_center(),
                    ),
                )
                .child(
                    self.metadata_entry(
                        sized_text((29. * u).max(14.))
                            .max_w_full()
                            .truncate()
                            .child(artist(&s.track)),
                    ),
                )
                .when(t == Contemporary, |d| d.child(self.keys(s, unit * 0.8, cx)));
            let body = row()
                .gap_6()
                .child(album_art)
                .child(div().w(px(1.)).h(px(h * 0.64)).bg(rgb(t.divider())))
                .child(list);
            if t == Contemporary {
                return root.child(body.relative().size_full().pr_8());
            }
            let footer = row()
                .justify_between()
                .when(t == Millennium, |d| {
                    d.child(t.logo().w(px(w * 0.16)).h(px(w * 0.032)))
                })
                .child(self.timeline(s, w * if vintage { 0.38 } else { 0.21 }, cx))
                .child(self.keys(s, unit * 0.82, cx));
            return self.deck(body, footer, w, h);
        }
        let track_line = |label: Div| {
            let side = if t == Contemporary { 40. * u } else { 20. };
            row()
                .gap_2()
                .child(label)
                .children(self.liked_indicator(&s.track, side))
        };
        let name = self.metadata_entry(self.playback_title(s, &name, u, cx));
        let info = self.metadata_entry(self.playback_subtitle(s, u, cx));
        let queue = self.target(Choice::Queue, cx).px_2().child(
            t.label("☰   Queue")
                .text_size(px((27. * u).max(14.)))
                .line_height(px((34. * u).max(20.))),
        );
        let keys = self.keys(s, unit, cx);
        let settings = self
            .target(Choice::Go(Page::SETTINGS), cx)
            .child(t.settings_icon((32. * u).max(22.)));
        let back = self
            .target(Choice::Back, cx)
            .child(t.logo().w(px(340. * u)).h(px(63. * u)));
        if t == Contemporary {
            return root.child(
                row()
                    .relative()
                    .size_full()
                    .justify_between()
                    .px(px(w * 0.055))
                    .child(self.dial(s, (w * 0.48).min(h * 0.87), cx))
                    .child(
                        col()
                            .w(relative(0.43))
                            .h(relative(0.82))
                            .justify_between()
                            .child(row().child(back))
                            .child(
                                col()
                                    .gap_1()
                                    .child(track_line(
                                        text(40. * u)
                                            .font_family("Saira")
                                            .text_color(rgb(0x96d9bd))
                                            .child(index),
                                    ))
                                    .child(name)
                                    .child(info),
                            )
                            .child(
                                row()
                                    .border_t_1()
                                    .border_color(rgb(0x49504e))
                                    .pt(px(55. * u))
                                    .justify_between()
                                    .child(queue)
                                    .child(keys)
                                    .child(settings),
                            ),
                    ),
            );
        }
        let inset = w * 0.06;
        let length = w - inset * 2. - if vintage { 56. } else { 95. };
        let ruler = self
            .progress_view(s, Layout::Ruler, length, cx)
            .id("tv-seek")
            .when_some(duration(s), |d, ms| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |p, e: &ClickEvent, _, cx| {
                        let x = f32::from(e.position().x) - inset - if vintage { 28. } else { 0. };
                        p.request(
                            Action::Control(Control::Seek(PositionMs::new(
                                ((x / length).clamp(0., 1.) * ms as f32) as u64,
                            ))),
                            cx,
                        )
                    }))
            });
        let mut back = Some(back);
        let footer = row()
            .relative()
            .justify_between()
            .h(relative(0.2))
            .child(
                row()
                    .w(relative(0.31))
                    .gap_3()
                    .when(!vintage, |d| d.children(back.take()))
                    .child(queue),
            )
            .child(keys)
            .child(
                row()
                    .justify_end()
                    .gap_4()
                    .w(relative(0.31))
                    .when_some(s.volume, |d, v| {
                        d.child(
                            t.label(&format!("Level    {v}%"))
                                .text_size(px((26. * u).max(14.))),
                        )
                    })
                    .child(settings),
            );
        let body = if vintage {
            row()
                .justify_between()
                .h(relative(0.54))
                .gap_6()
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap_3()
                        .child(
                            row()
                                .gap_6()
                                .children(back)
                                .child(t.label("Stereo Receiver")),
                        )
                        .child(name)
                        .child(info),
                )
                .child(
                    // Proportional clock digits must not resize the marquee on each tick.
                    col()
                        .flex_none()
                        .w(px(32. + 220. * u))
                        .gap_3()
                        .px_4()
                        .border_l_1()
                        .border_color(rgb(0xb6aa99))
                        .font_family("Barlow Condensed")
                        .child(track_line(t.label("Track")))
                        .child(
                            text((425. / index.len() as f32).min(43.) * u)
                                .whitespace_nowrap()
                                .child(index),
                        )
                        .child(t.label("Elapsed"))
                        .child(text(60. * u).child(time(elapsed(s)))),
                )
                .child(self.album(s, (h * 0.41).min(w * 0.25), cx))
        } else {
            let cover_side = (h * 0.48).min(w * 0.29);
            let gap = 82. * u;
            row()
                .h(relative(0.6))
                .gap(px(gap))
                .child(self.album(s, cover_side, cx))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(26. * u))
                        .child(track_line(t.label(&format!("Track   {index}"))))
                        .child(name)
                        .child(info)
                        .child(
                            row()
                                .justify_between()
                                .gap(px(10.))
                                .flex_wrap()
                                .child(
                                    col()
                                        .child(t.label("Elapsed"))
                                        .child(clock(&time(elapsed(s)), 2.45 * u)),
                                )
                                .when_some(
                                    position.filter(|_| s.status != PlaybackStatus::Idle),
                                    |d, (index, total)| {
                                        d.child(self.music_calendar(index, total, u))
                                    },
                                ),
                        ),
                )
        };
        root.child(
            col()
                .relative()
                .px(px(inset))
                .size_full()
                .justify_end()
                .child(body)
                .child(
                    row()
                        .h(relative(if vintage { 0.23 } else { 0.13 }))
                        .child(div().flex_1().child(ruler))
                        .when(!vintage, |d| {
                            d.child(
                                text(22.)
                                    .font_family("M PLUS 1 Code")
                                    .child(time(duration(s))),
                            )
                        }),
                )
                .child(footer),
        )
    }

    fn music_calendar(&self, playing: usize, total: usize, scale: f32) -> Div {
        let (bank, columns) = calendar_bank(playing, total);
        let width = px((35. * scale).max(20.) * 10. / columns as f32);
        let height = px((27. * scale).max(20.));
        let gutter = px((4. * scale).max(2.));
        let digits = self.theme.style().clock;
        col()
            .gap_1()
            .child(self.theme.label("Music calendar"))
            .children(bank.clone().step_by(columns).map(|start| {
                row()
                    .gap(gutter)
                    .children((start..(start + columns).min(bank.end)).map(|index| {
                        let current = index == playing;
                        let played = index < playing;
                        row()
                            .justify_center()
                            .w(width)
                            .h(height)
                            .bg(rgb(if current { 0xa4dbf9 } else { 0x192a34 }))
                            .text_color(rgb(if current { 0x101b23 } else { 0xa4dbf9 }))
                            .when(played, |d| d.opacity(0.42))
                            .child(
                                text(if index < 99 { 14. } else { 11. })
                                    .whitespace_nowrap()
                                    .font_family(digits)
                                    .child(format!("{:02}", index + 1)),
                            )
                    }))
            }))
    }

    pub fn scroll_playlist_shelf(&self, left: bool) {
        let shelf = &self.playlist_scroll;
        let offset = shelf.offset();
        let left_edge = shelf.bounds().left();
        let current = left_edge - offset.x;
        let mut covers = (0..)
            .map_while(|index| shelf.bounds_for_item(index))
            .map(|bounds| bounds.left());
        let target = if left {
            covers
                .take_while(|position| *position < current - px(1.))
                .last()
        } else {
            covers.find(|position| *position > current + px(1.))
        };
        if let Some(target) = target {
            let x = (left_edge - target).clamp(-shelf.max_offset().x, px(0.));
            shelf.set_offset(gpui::point(x, offset.y));
        }
    }

    fn timeline(&self, s: &Playback, width: f32, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let clock = |ms| text(16.).font_family(t.style().clock).child(time(ms));
        let center = self.bar.read(cx).center.clone();
        let strip = self
            .progress_view(s, Layout::Strip, width, cx)
            .w(px(width))
            .flex_shrink_0()
            .id("strip-seek")
            .when_some(duration(s), |d, ms| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |p, e: &ClickEvent, _, cx| {
                        let ratio = (0.5 + f32::from(e.position().x - center.get().x) / width)
                            .clamp(0., 1.);
                        p.request(
                            Action::Control(Control::Seek(PositionMs::new(
                                (ratio * ms as f32) as u64,
                            ))),
                            cx,
                        );
                    }))
            });
        row()
            .gap_3()
            .when(t == Millennium, |d| {
                d.bg(rgb(t.style().surface)).rounded_sm().px_3().py_1()
            })
            .child(clock(elapsed(s)).text_color(rgb(t.style().active)))
            .child(strip)
            .child(clock(duration(s)))
    }

    pub fn home(&self, s: &Playback, w: f32, h: f32, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let style = t.style();
        let zoom = (w / 1152.).min(h / 648.).max(1.);
        let side = (w * 0.155).min(h * 0.255).max(86.);
        let next_offset = self.library.next_offset();
        let shelf = |tracks: &[Track], big: bool, cx: &mut Context<Self>| {
            row()
                .id(if big {
                    "playlist-shelf"
                } else {
                    "recent-shelf"
                })
                .when(big, |d| {
                    d.pt(px(3.))
                        .w_full()
                        .min_w_0()
                        .overflow_x_scroll()
                        .restrict_scroll_to_axis()
                        .track_scroll(&self.playlist_scroll)
                })
                .when(!big, |d| d.flex_wrap())
                .gap_2()
                .when(big, |d| {
                    d.child(
                        self.target(Choice::OpenLikedSongs, cx)
                            .flex_none()
                            .flex_col()
                            .items_start()
                            .gap_2()
                            .p_1()
                            .child(t.liked_songs().h(px(side)).flex_shrink_0())
                            .child(
                                text(if t == Millennium { 13. } else { 16. }).child("Liked Songs"),
                            ),
                    )
                })
                .children(tracks.iter().enumerate().filter_map(|(index, track)| {
                    let play = track.play()?;
                    let choice = if big {
                        Choice::OpenPlaylist(index)
                    } else {
                        Choice::Play(play)
                    };
                    Some(
                        self.target(choice, cx)
                            .gap_2()
                            .p_1()
                            .when(big, |d| d.flex_none().flex_col().items_start())
                            .child(self.cover(
                                track.thumbnail(),
                                if big { side } else { 46. * zoom },
                                cx.weak_entity(),
                            ))
                            .child(
                                col()
                                    .w(px(if big {
                                        side
                                    } else {
                                        (0.17 * w - 72. * zoom).max(84.)
                                    }))
                                    .child(
                                        text(if t == Millennium { 13. } else { 16. })
                                            .truncate()
                                            .child(title(track)),
                                    )
                                    .when(!big, |d| {
                                        d.child(
                                            text(12.)
                                                .truncate()
                                                .text_color(rgb(style.secondary))
                                                .child(artist(track)),
                                        )
                                    }),
                            ),
                    )
                }))
                .when_some(
                    next_offset.filter(|_| big && self.library.message.is_none()),
                    |d, offset| {
                        let owner = cx.weak_entity();
                        d.child(div().relative().flex_none().w(px(1.)).h(px(side)).child(
                            when_visible(move |cx| {
                                cx.defer(move |cx| {
                                    let _ = owner.update(cx, |p, cx| {
                                        if p.page == Home
                                            && p.library.message.is_none()
                                            && p.library.next_offset() == Some(offset)
                                        {
                                            p.library.fetch(offset, None, cx);
                                        }
                                    });
                                });
                            }),
                        ))
                    },
                )
        };
        let playlists = self.library.items(&self.playlists);
        let body = col()
            .gap_2()
            .child(
                row()
                    .justify_between()
                    .child(t.logo().w(rems(10.)).h(rems(1.8)))
                    .child(
                        row()
                            .gap_1()
                            .child(
                                self.target(Choice::Go(Page::SETTINGS), cx)
                                    .child(t.settings_icon(22.)),
                            )
                            .child(
                                self.target(Choice::AskExit, cx).child(
                                    gpui::svg()
                                        .data(include_bytes!("../assets/power.svg"))
                                        .size(px(20.))
                                        .text_color(rgb(style.secondary)),
                                ),
                            ),
                    ),
            )
            .child(
                row()
                    .justify_between()
                    .flex_wrap()
                    .child(t.heading(
                        if self.library.linked {
                            "Your playlists"
                        } else {
                            "Playlists"
                        },
                        w * 0.56,
                        30. * zoom,
                    ))
                    .child(
                        row()
                            .gap_2()
                            .child(self.button("←", Choice::ScrollPlaylists { left: true }, cx))
                            .child(self.button("→", Choice::ScrollPlaylists { left: false }, cx))
                            .child(
                                self.target(Choice::Go(Library), cx)
                                    .px_2()
                                    .text_color(rgb(style.active))
                                    .child(text(15.).child(if self.library.busy.is_some() {
                                        "Loading…"
                                    } else if self.library.linked {
                                        "Library"
                                    } else {
                                        "Link library"
                                    })),
                            ),
                    ),
            )
            .child(shelf(playlists, true, cx))
            .child(t.heading("Recently played", w * 0.7, 23. * zoom))
            .when(self.recent.is_empty(), |d| {
                d.child(text(16.).child("No recently played tracks yet."))
            })
            .when(!self.recent.is_empty(), |d| {
                d.child(shelf(&self.recent, false, cx))
            });
        let footer = row()
            .justify_between()
            .child(
                self.target(Choice::Go(Playing), cx)
                    .gap_3()
                    .child(self.cover(s.track.thumbnail(), 46. * zoom, cx.weak_entity()))
                    .child(
                        col()
                            .max_w(px(w * 0.20))
                            .child(
                                t.label(if s.status == PlaybackStatus::Playing {
                                    "Now playing"
                                } else {
                                    "Last played"
                                })
                                .text_color(rgb(style.active)),
                            )
                            .child(
                                text(17.)
                                    .font_family(style.title)
                                    .truncate()
                                    .child(title(&s.track)),
                            )
                            .child(text(13.).truncate().child(artist(&s.track))),
                    )
                    .children(self.liked_indicator(&s.track, 26. * zoom)),
            )
            .when(w >= 760., |d| d.child(self.timeline(s, w * 0.24, cx)))
            .child(self.keys(s, 48. * zoom, cx));
        let body =
            body.when_some(
                self.library.message.filter(|_| self.library.busy.is_none()),
                |d, msg| {
                    d.child(row().gap_2().child(text(14.).child(msg)).when_some(
                        next_offset,
                        |d, offset| {
                            d.child(self.button("Retry", Choice::LoadPlaylists(offset), cx))
                        },
                    ))
                },
            );
        self.deck(body, footer, w, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_calendar_widens_cells_for_large_track_numbers() {
        assert_eq!(calendar_bank(4, 14), (0..14, 10));
        assert_eq!(calendar_bank(19, 50), (0..20, 10));
        assert_eq!(calendar_bank(20, 50), (20..40, 10));
        assert_eq!(calendar_bank(49, 50), (40..50, 10));
        assert_eq!(calendar_bank(9999, 10000), (9990..10000, 5));
        assert_eq!(calendar_bank(10000, 10001), (10000..10001, 5));
    }

    #[test]
    fn track_counter_keeps_all_digits_and_compacts_large_totals() {
        assert_eq!(track_counter(15, 128), "16  /  128");
        assert_eq!(track_counter(9999, 10000), "10000 / 10000");
    }

    #[test]
    fn only_visible_parts_of_a_cover_trigger_loading() {
        let rect = |y, h| Bounds::new(gpui::point(px(0.), px(y)), size(px(86.), px(h)));
        let viewport = rect(0., 80.);
        let shelf = rect(10., 50.);
        assert!(cover_visible(rect(59., 86.), shelf, viewport));
        assert!(!cover_visible(rect(60., 86.), shelf, viewport));
        assert!(!cover_visible(rect(-86., 86.), rect(-100., 200.), viewport));
        assert!(!cover_visible(rect(0., 86.), rect(80., 50.), viewport));
    }
}
