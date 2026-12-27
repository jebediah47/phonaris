use super::*;
use crate::display::time;
use gpui::{Div, FontWeight, relative, rems};
use soloist::DurationMs;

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
    pub fn queue(
        &self,
        state: &Playback,
        focus: usize,
        rows: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let s = self.theme.style();
        let position = self.motion.queue_position(
            |index| {
                index
                    .saturating_sub(rows / 2)
                    .min((state.queue.len() + 1).saturating_sub(rows))
            },
            focus,
        );
        let start = position.floor() as usize;
        let list = div()
            .flex()
            .flex_col()
            .relative()
            .top(rems(-3. * position.fract()))
            .px_2()
            .children(
                state
                    .tracks()
                    .enumerate()
                    .skip(start)
                    .take(rows + usize::from(position.fract() > 0.))
                    .map(|(i, track)| {
                        let playing = i == state.index;
                        div()
                            .id(("track", i))
                            .flex()
                            .items_center()
                            .h(rems(3.))
                            .flex_none()
                            .px_2()
                            .gap_2()
                            .border_2()
                            .border_color(
                                rgb(s.active).opacity(self.motion.highlight(Focus::Queue(i))),
                            )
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
            );
        div().size_full().overflow_hidden().child(list)
    }
}
