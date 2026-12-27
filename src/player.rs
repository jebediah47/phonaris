use super::*;
use crate::{
    display::*,
    theme::{Theme::*, artwork},
};
use gpui::{ClickEvent, Div, FontWeight, ObjectFit, StyledImage, relative, rems};
use soloist::{DurationMs, PositionMs};

impl Player {
    pub fn toggle(state: &Playback) -> Control {
        if state.status == PlaybackStatus::Playing {
            Control::Pause
        } else {
            Control::Play
        }
    }
    pub fn show_queue(&mut self, index: usize, cx: &mut Context<Self>) {
        self.queue_focus = if self.queue_focus.is_some() {
            None
        } else {
            Some(index)
        };
        cx.notify();
    }
    fn transport(&self, control: Control, mini: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, icon) = match control {
            Control::Previous => ("Previous", self.theme.previous()),
            Control::Next => ("Next", self.theme.next()),
            Control::Pause => ("Pause", self.theme.pause()),
            Control::Play => ("Play", self.theme.play()),
            _ => unreachable!(),
        };
        let center = matches!(control, Control::Play | Control::Pause);
        let width = if mini {
            40.
        } else if self.theme == Vintage {
            72.
        } else {
            62.
        };
        let key = match self.theme {
            Vintage if center && id == "Pause" => Some(artwork!("vintage-pressed")),
            Vintage => Some(artwork!("vintage-key")),
            Millennium => Some(artwork!("millennium-key")),
            Contemporary => None,
        };
        div()
            .id(id)
            .relative()
            .w(px(width))
            .h(px(42.))
            .flex()
            .items_center()
            .justify_center()
            .when_some(key.filter(|_| !mini), |d, key| {
                d.child(
                    key.absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Fill),
                )
            })
            .child(
                icon.size(px(if center && !mini && self.theme == Contemporary {
                    32.
                } else {
                    24.
                })),
            )
            .when(self.progress.is_none(), |d| {
                d.cursor_pointer()
                    .hover(|s| s.opacity(0.7))
                    .on_click(cx.listener(move |player, _, _, cx| {
                        player.request(Action::Control(control.clone()), cx)
                    }))
            })
    }
    pub fn queue(
        &self,
        state: &Playback,
        focus: usize,
        rows: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let s = self.theme.style();
        let start = focus
            .saturating_sub(rows / 2)
            .min((state.queue.len() + 1).saturating_sub(rows));
        div()
            .flex()
            .flex_col()
            .justify_center()
            .size_full()
            .px_2()
            .children(
                state
                    .tracks()
                    .enumerate()
                    .skip(start)
                    .take(rows)
                    .map(|(i, track)| {
                        let playing = i == state.index;
                        div()
                            .id(("track", i))
                            .flex()
                            .items_center()
                            .h(rems(3.))
                            .px_2()
                            .gap_2()
                            .border_2()
                            .border_color(if self.keyboard_focus && i == focus {
                                rgb(s.active).into()
                            } else {
                                gpui::transparent_black()
                            })
                            .when(playing, |d| d.bg(rgb(self.theme.selection())))
                            .text_color(rgb(if playing { s.active } else { s.text }))
                            .text_sm()
                            .font_weight(if playing {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .when_some(track.play(), |d, control| {
                                d.cursor_pointer()
                                    .hover(|style| style.text_color(rgb(s.active)))
                                    .on_click(cx.listener(move |player, _, _, cx| {
                                        player.queue_focus = None;
                                        player.request(Action::Control(control.clone()), cx)
                                    }))
                            })
                            .child(div().w(rems(3.25)).font_family(s.clock).child(format!(
                                "{} {:02}",
                                if playing { "▶" } else { "  " },
                                i + 1
                            )))
                            .child(self.cover(track.thumbnail(), 32., cx.weak_entity()))
                            .child(
                                div().flex_1().min_w_0().truncate().mr_4().child(
                                    track
                                        .title
                                        .as_ref()
                                        .map(|name| name.as_str())
                                        .unwrap_or("Untitled")
                                        .to_owned(),
                                ),
                            )
                            .child(
                                div()
                                    .w(relative(0.27))
                                    .truncate()
                                    .text_color(rgb(s.secondary))
                                    .child(
                                        track
                                            .artist
                                            .as_ref()
                                            .map(|name| name.as_str())
                                            .unwrap_or_default()
                                            .to_owned(),
                                    ),
                            )
                            .child(
                                div()
                                    .w(rems(3.375))
                                    .text_right()
                                    .font_family(s.clock)
                                    .child(time(track.duration_ms.map(DurationMs::into_inner))),
                            )
                    }),
            )
    }

    pub fn playback(&self, state: &Playback, window: &Window, cx: &mut Context<Self>) -> Div {
        let size = window.viewport_size();
        let width = f32::from(size.width);
        let mini = width < 540. || size.height < px(264.);
        let s = self.theme.style();
        let elapsed = state.elapsed_ms().map(PositionMs::into_inner);
        let title = state
            .track
            .title
            .as_ref()
            .map(|name| name.as_str())
            .unwrap_or("No track selected");
        let title = self.message.as_deref().unwrap_or(title);
        let index = state.index;
        let toggle = Self::toggle(state);
        let root = div().size_full().flex().flex_col().justify_center();
        if mini {
            let root = root.relative().child(
                self.theme
                    .panel()
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            );
            if let Some(focus) = self.queue_focus {
                return root.child(self.queue(state, focus, 1, cx));
            }
            return root.child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .px_3()
                    .gap_3()
                    .child(
                        div()
                            .id("Settings")
                            .cursor_pointer()
                            .child(self.theme.mark().w(px(38.)).h(px(24.)))
                            .on_click(cx.listener(|p, _, _, cx| {
                                p.navigate(Page::Settings);
                                cx.notify()
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(if self.theme == Millennium { 17. } else { 16. }))
                                    .child(title.to_owned()),
                            )
                            .child(
                                div()
                                    .font_family(s.clock)
                                    .text_color(rgb(s.active))
                                    .text_sm()
                                    .child(format!(
                                        "{} / {}",
                                        time(elapsed),
                                        time(state.track.duration_ms.map(DurationMs::into_inner))
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .child(self.transport(toggle, true, cx))
                            .child(self.transport(Control::Next, true, cx)),
                    ),
            );
        }
        let vintage = self.theme == Vintage;
        let digital = self.theme == Millennium;
        let panel = match self.theme {
            Vintage => Some(artwork!("vintage-panel")),
            Millennium => Some(artwork!("millennium-panel")),
            Contemporary => None,
        };
        let height = if vintage { 197. } else { 187. };
        let duration = state.track.duration_ms.map(DurationMs::into_inner);
        let inset = if vintage { 56. } else { 28. };
        let scale_width = width - 2. * inset - if digital { 82. } else { 0. };
        let scale = self.queue_focus.is_none().then(|| {
            self.progress_view(state, Layout::Ruler, scale_width, cx)
                .id("Seek")
                .when(digital, |d| d.w(px(scale_width)))
                .when_some(duration, |d, ms| {
                    d.cursor_pointer()
                        .on_click(cx.listener(move |p, event: &ClickEvent, _, cx| {
                            let ratio = ((f32::from(event.position().x) - inset) / scale_width)
                                .clamp(0., 1.);
                            p.request(
                                Action::Control(Control::Seek(PositionMs::new(
                                    (ratio * ms as f32) as u64,
                                ))),
                                cx,
                            );
                        }))
                })
        });
        let track_number = format!("{:02} / {:02}", index + 1, state.queue.len() + 1);
        let body_inset = 28.;
        let cover_side = 52.;
        let body_gap = 16.;
        let clock_unit = if width < 650. { 0.68 } else { 1. };
        let clock_width = 195. * clock_unit;
        let title_width = width - 2. * body_inset - cover_side - 2. * body_gap - clock_width;
        let counter = || {
            div()
                .font_family(s.clock)
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(if vintage { 18. } else { 16. }))
        };
        let body = div()
            .h(px(height))
            .px(px(body_inset))
            .pt(px(if vintage { 15. } else { 21. }))
            .when(digital, |d| {
                d.child(
                    div()
                        .flex()
                        .justify_between()
                        .text_color(rgb(s.active))
                        .child(self.theme.label(&format!("Track   {track_number}")))
                        .child(self.theme.label("Elapsed").w(px(clock_width))),
                )
            })
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(body_gap))
                    .child(self.cover(state.track.cover.as_ref(), cover_side, cx.weak_entity()))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(self.playback_title(state, title, title_width, 1., window, cx))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .line_height(px(24.))
                                    .text_color(rgb(s.secondary))
                                    .text_size(px(if digital { 17. } else { 16. }))
                                    .child(
                                        div().truncate().flex_shrink_0().max_w_full().child(
                                            state
                                                .track
                                                .artist
                                                .as_ref()
                                                .map(|name| name.as_str())
                                                .unwrap_or(state.status.as_str())
                                                .to_owned(),
                                        ),
                                    )
                                    .when_some(state.track.album.clone(), |d, a| {
                                        d.child(div().truncate().child(format!("/  {a}")))
                                    }),
                            ),
                    )
                    .when(digital, |d| {
                        d.child(
                            clock(&time(elapsed), clock_unit)
                                .w(px(clock_width))
                                .flex_shrink_0(),
                        )
                    })
                    .when(vintage, |d| {
                        d.child(
                            div()
                                .flex()
                                .gap_8()
                                .pt_2()
                                .child(
                                    div()
                                        .child(self.theme.label("Track"))
                                        .child(counter().child(track_number.clone())),
                                )
                                .child(
                                    div()
                                        .child(self.theme.label("Elapsed"))
                                        .child(counter().child(time(elapsed))),
                                ),
                        )
                    })
                    .when(self.theme == Contemporary, |d| {
                        d.child(counter().mt_2().child(track_number))
                    }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(28.))
                    .right(px(28.))
                    .top(px(if vintage {
                        95.
                    } else if digital {
                        130.
                    } else {
                        103.
                    }))
                    .children(scale),
            )
            .when(!vintage, |d| {
                d.child(
                    counter()
                        .absolute()
                        .left(px(28.))
                        .right(px(28.))
                        .top(px(if digital { 138. } else { 149. }))
                        .flex()
                        .justify_between()
                        .child(div().text_color(rgb(s.active)).child(if digital {
                            String::new()
                        } else {
                            time(elapsed)
                        }))
                        .child(div().text_color(rgb(s.secondary)).child(time(duration))),
                )
            });
        let footer = div()
            .h(px(264. - height))
            .mx(px(28.))
            .flex()
            .justify_between()
            .items_center()
            .when(self.theme == Contemporary, |d| {
                d.border_t_1().border_color(rgb(0x3c4240))
            })
            .child(
                div()
                    .id("Queue")
                    .gap_2()
                    .when(self.theme == Contemporary, |d| {
                        d.child(div().flex().flex_col().gap(px(3.)).children(
                            [17., 17., 11.].map(|w| div().w(px(w)).h(px(1.6)).bg(rgb(s.text))),
                        ))
                    })
                    .child(self.theme.label(if self.queue_focus.is_some() {
                        "Close"
                    } else {
                        "Queue"
                    }))
                    .w(px(126.))
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .hover(|h| h.text_color(rgb(s.active)))
                    .on_click(cx.listener(move |p, _, _, cx| p.show_queue(index, cx))),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(self.transport(Control::Previous, false, cx))
                    .child(self.transport(toggle, false, cx))
                    .child(self.transport(Control::Next, false, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .w(px(126.))
                    .when_some(state.volume, |d, v| {
                        d.child(
                            div()
                                .flex()
                                .gap_3()
                                .items_center()
                                .child(
                                    self.theme
                                        .label(if self.theme == Contemporary {
                                            "Output"
                                        } else {
                                            "Level"
                                        })
                                        .text_color(rgb(s.secondary)),
                                )
                                .child(
                                    counter()
                                        .text_color(rgb(if digital { s.active } else { s.text }))
                                        .child(format!("{v}%")),
                                ),
                        )
                    })
                    .child(
                        self.theme
                            .label("Settings")
                            .text_color(rgb(s.secondary))
                            .id("Settings")
                            .cursor_pointer()
                            .hover(|h| h.text_color(rgb(s.active)))
                            .on_click(cx.listener(|p, _, _, cx| {
                                p.navigate(Page::Settings);
                                cx.notify()
                            })),
                    ),
            );
        root.child(
            div()
                .relative()
                .h(px(264.))
                .w_full()
                .when_some(panel, |d, img| {
                    d.child(
                        img.absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    )
                })
                .child(if let Some(focus) = self.queue_focus {
                    self.theme
                        .base()
                        .h(px(height))
                        .child(self.queue(state, focus, 3, cx))
                } else {
                    body.relative()
                })
                .child(footer.relative()),
        )
    }
}
