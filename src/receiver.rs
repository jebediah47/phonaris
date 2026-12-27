use super::*;
use display::{clock, display_title, scale, time};
use gpui::{ClickEvent, Div, ObjectFit, PathBuilder, StyledImage, canvas, point, relative};
use interface::{Page::*, col, row, text};
use soloist::{DurationMs, PositionMs};
use theme::{Theme::*, artwork, photo};

fn duration(s: &Playback) -> Option<u64> {
    s.track.duration_ms.map(DurationMs::into_inner)
}
fn elapsed(s: &Playback) -> Option<u64> {
    s.elapsed_ms().map(PositionMs::into_inner)
}
fn fraction(s: &Playback) -> Option<f32> {
    elapsed(s)
        .zip(duration(s))
        .map(|(a, b)| a as f32 / b as f32)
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
fn album(t: &Track) -> String {
    t.album
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_default()
}

impl Player {
    fn cover(&self, t: &Track, side: f32) -> gpui::Img {
        let img = if let Some(image) = t
            .cover
            .as_ref()
            .and_then(|u| self.covers.get(u))
            .and_then(Option::as_ref)
        {
            gpui::img(image.clone())
        } else if std::env::var_os("PHONARIS_DEMO").is_some() && t.album.is_some() {
            photo!("soundings")
        } else {
            photo!("record")
        };
        img.size(px(side)).object_fit(ObjectFit::Cover)
    }
    fn dial(&self, s: &Playback, side: f32, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let progress = fraction(s).unwrap_or_default();
        let ms = duration(s);
        let origin = std::rc::Rc::new(std::cell::Cell::new(point(px(0.), px(0.))));
        let painted = origin.clone();
        let ring = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let center = bounds.center();
                painted.set(center);
                for (start, end, color) in [
                    (0, progress * 120.0, 0x96d9bd),
                    ((progress * 120.).floor() as i32 + 1, 120., 0x65716e),
                ] {
                    let mut path = PathBuilder::stroke(px(1.3));
                    for i in start..=end as i32 {
                        let angle = (120. + i as f32 * 2.5).to_radians();
                        let at = |r: f32| {
                            center + point(px(angle.cos() * r * side), px(angle.sin() * r * side))
                        };
                        path.move_to(at(0.49));
                        path.line_to(at(if i % 10 == 0 { 0.46 } else { 0.48 }));
                    }
                    if let Ok(p) = path.build() {
                        window.paint_path(p, rgb(color))
                    }
                }
                let a = (120. + 300. * progress).to_radians();
                let mut path = PathBuilder::stroke(px(3.));
                path.move_to(center + point(px(a.cos() * side * 0.43), px(a.sin() * side * 0.43)));
                path.line_to(
                    center + point(px(a.cos() * side * 0.495), px(a.sin() * side * 0.495)),
                );
                if let Ok(p) = path.build() {
                    window.paint_path(p, rgb(0x96d9bd))
                }
            },
        )
        .size_full()
        .absolute();
        row()
            .id("dial")
            .relative()
            .justify_center()
            .size(px(side))
            .flex_shrink_0()
            .child(ring)
            .child(self.cover(&s.track, side * 0.62))
            .child(
                row()
                    .absolute()
                    .bottom(px(side * 0.025))
                    .gap_2()
                    .font_family("Saira")
                    .child(
                        text(side * 0.06)
                            .text_color(rgb(0x96d9bd))
                            .child(time(elapsed(s))),
                    )
                    .child(
                        text(side * 0.043)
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
            keys = keys.child(
                self.target(Choice::Request(Action::Control(c)), cx)
                    .relative()
                    .w(px(unit * if modern { 1. } else { 1.52 }))
                    .h(px(unit))
                    .when(modern, |d| d.rounded_full())
                    .when(modern && center, |d| {
                        d.bg(rgb(0x96d9bd)).when(
                            self.keyboard_focus
                                && self.queue_focus.is_none()
                                && self.cursor + 1 == self.choices.borrow().len(),
                            |d| d.border_color(rgb(0xffffff)),
                        )
                    })
                    .when_some(key, |d, key| {
                        d.child(
                            key.absolute()
                                .inset_0()
                                .size_full()
                                .object_fit(ObjectFit::Fill),
                        )
                    })
                    .child(icon.size(px(unit * 0.45))),
            );
        }
        keys
    }
    pub fn receiver(&self, s: &Playback, w: f32, h: f32, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let vintage = t == Vintage;
        let u = (w / 1920.).min(h / 1080.);
        let unit = (108. * u).max(46.);
        let bg = match t {
            Contemporary => photo!("contemporary"),
            Vintage => photo!("vintage"),
            Millennium => photo!("millennium"),
        };
        let root = t
            .base()
            .relative()
            .size_full()
            .child(bg.absolute().size_full().object_fit(ObjectFit::Fill));
        let index = format!("{:02}  /  {:02}", s.index + 1, s.queue.len() + 1);
        let name = self.message.clone().unwrap_or_else(|| title(&s.track));
        let info = row()
            .gap_4()
            .w_full()
            .child(
                text((38. * u).max(16.))
                    .truncate()
                    .max_w_full()
                    .flex_shrink_0()
                    .child(artist(&s.track)),
            )
            .child(
                text((36. * u).max(15.))
                    .truncate()
                    .child(format!("/    {}", album(&s.track))),
            );
        if let Some(focus) = self.queue_focus {
            let count = ((h - 150.) / 48.).floor() as usize;
            return root.child(
                row()
                    .relative()
                    .bg(rgb(t.style().surface))
                    .size_full()
                    .child(
                        col()
                            .items_center()
                            .justify_center()
                            .w(relative(0.39))
                            .gap_3()
                            .child(self.dial(s, (w * 0.32).min(h * 0.53), cx))
                            .child(text(28.).max_w_full().truncate().child(name))
                            .child(text(17.).truncate().child(artist(&s.track)))
                            .child(self.keys(s, unit * 0.8, cx)),
                    )
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(rgb(t.style().surface))
                            .px_6()
                            .py_5()
                            .child(
                                row()
                                    .justify_between()
                                    .child(text(34.).child("Queue"))
                                    .child(self.target(Choice::Queue, cx).px_3().child("Close  ×")),
                            )
                            .child(self.queue(s, focus, count, cx)),
                    ),
            );
        }
        let queue = self.target(Choice::Queue, cx).px_2().child(
            t.label("☰   Queue")
                .text_size(px((27. * u).max(14.)))
                .line_height(px((34. * u).max(20.))),
        );
        let keys = self.keys(s, unit, cx);
        let settings = self
            .target(Choice::Go(Settings), cx)
            .child(text((46. * u).max(25.)).child("⚙"));
        let home = self
            .target(Choice::Go(Home), cx)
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
                            .child(row().child(home))
                            .child(
                                col()
                                    .gap_1()
                                    .child(
                                        text(40. * u)
                                            .font_family("Saira")
                                            .text_color(rgb(0x96d9bd))
                                            .child(index),
                                    )
                                    .child(text(124. * u).truncate().child(name))
                                    .child(text(51. * u).truncate().child(artist(&s.track)))
                                    .child(
                                        text(39. * u)
                                            .truncate()
                                            .text_color(rgb(0xb7c0bd))
                                            .child(album(&s.track)),
                                    ),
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
        let ruler = scale(t, length, duration(s), fraction(s))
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
        let mut home = Some(home);
        let footer = row()
            .relative()
            .justify_between()
            .h(relative(0.2))
            .child(
                row()
                    .w(relative(0.31))
                    .gap_3()
                    .when(!vintage, |d| d.children(home.take()))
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
                                .children(home)
                                .child(t.label("Stereo Receiver    |    PA-76")),
                        )
                        .child(
                            text(135. * u)
                                .font_family("Fraunces")
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .truncate()
                                .child(name),
                        )
                        .child(info),
                )
                .child(
                    col()
                        .gap_3()
                        .px_4()
                        .border_l_1()
                        .border_color(rgb(0xb6aa99))
                        .font_family("Barlow Condensed")
                        .child(t.label("Track"))
                        .child(text(43. * u).child(index))
                        .child(t.label("Elapsed"))
                        .child(text(60. * u).child(time(elapsed(s)))),
                )
                .child(self.cover(&s.track, (h * 0.41).min(w * 0.25)))
        } else {
            row()
                .h(relative(0.6))
                .gap(px(82. * u))
                .child(self.cover(&s.track, (h * 0.48).min(w * 0.29)))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(26. * u))
                        .child(t.label(&format!("Track   {index}")))
                        .child(display_title(t, &name, w * 0.53, 3.55 * u))
                        .child(info)
                        .child(
                            row()
                                .justify_between()
                                .child(
                                    col()
                                        .child(t.label("Elapsed"))
                                        .child(clock(&time(elapsed(s)), 2.45 * u)),
                                )
                                .child(
                                    col().gap_1().child(t.label("Music calendar")).child(
                                        row().gap_1().children(
                                            (s.index / 4 * 4
                                                ..=s.queue.len().min(s.index / 4 * 4 + 3))
                                                .map(|i| {
                                                    text(16.)
                                                        .p_1()
                                                        .bg(rgb(if i == s.index {
                                                            0xa4dbf9
                                                        } else {
                                                            0x192a34
                                                        }))
                                                        .text_color(rgb(if i == s.index {
                                                            0x101b23
                                                        } else {
                                                            0xa4dbf9
                                                        }))
                                                        .child(format!("{:02}", i + 1))
                                                }),
                                        ),
                                    ),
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

    pub fn home(&self, s: &Playback, w: f32, h: f32, cx: &mut Context<Self>) -> Div {
        let side = (w * 0.155).min(h * 0.27).max(86.);
        let shelf = |tracks: &[Track], big: bool, cx: &mut Context<Self>| {
            row()
                .flex_wrap()
                .gap_3()
                .children(tracks.iter().filter_map(|t| {
                    let play = t.play()?;
                    Some(
                        self.target(Choice::Play(play), cx)
                            .gap_2()
                            .p_1()
                            .when(big, |d| d.flex_col().items_start())
                            .child(self.cover(t, if big { side } else { 54. }))
                            .child(
                                col()
                                    .w(px(if big { side } else { 115. }))
                                    .child(text(17.).truncate().child(title(t)))
                                    .when(!big, |d| {
                                        d.child(
                                            text(13.)
                                                .truncate()
                                                .text_color(rgb(0xb7c0bd))
                                                .child(artist(t)),
                                        )
                                    }),
                            ),
                    )
                }))
        };
        col()
            .gap_4()
            .child(
                row()
                    .justify_between()
                    .child(Contemporary.logo().w(px(160.)).h(px(32.)))
                    .child(
                        self.target(Choice::Go(Settings), cx)
                            .child(text(28.).child("⚙")),
                    ),
            )
            .child(text(31.).child("Your playlists"))
            .child(if self.playlists.is_empty() {
                text(17.).child("Play a playlist through Spotify Connect to see it here.")
            } else {
                shelf(&self.playlists, true, cx)
            })
            .child(text(23.).child("Recently played"))
            .child(if self.recent.is_empty() {
                text(17.).child("Choose Phonaris in Spotify to start listening.")
            } else {
                shelf(&self.recent, false, cx)
            })
            .child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .border_t_1()
                    .border_color(rgb(0x48534f))
                    .pt_3()
                    .child(
                        self.target(Choice::Go(Playing), cx)
                            .px_3()
                            .gap_4()
                            .child(Contemporary.mark().w(px(40.)).h(px(25.)))
                            .child(
                                col()
                                    .max_w(px(w * 0.28))
                                    .child(text(14.).text_color(rgb(0x96d9bd)).child("Now playing"))
                                    .child(text(18.).truncate().child(title(&s.track))),
                            ),
                    )
                    .child(text(16.).font_family("Saira").child(format!(
                        "{}   /   {}",
                        time(elapsed(s)),
                        time(duration(s))
                    )))
                    .child(self.keys(s, 48., cx)),
            )
    }
}
