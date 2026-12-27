use super::*;
use crate::display::time;
use gpui::{Div, FontWeight, ScrollStrategy, Stateful, relative, rems, uniform_list};
use scrollbar::{GUTTER, scrollbar};
use soloist::DurationMs;

const QUEUE_ROW_HEIGHT: f32 = 3.;

impl Player {
    pub fn toggle(state: &Playback) -> Control {
        if state.status == PlaybackStatus::Playing {
            Control::Pause
        } else {
            Control::Play
        }
    }

    pub fn show_queue(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.queue_focus.take().is_none() {
            self.queue_focus = Some(index);
            self.queue_scroll
                .scroll_to_item_strict(index, ScrollStrategy::Center);
        }
        cx.notify();
    }

    pub fn focus_queue(&mut self, index: usize, window: &Window) {
        self.queue_focus = Some(index);
        let scroll = self.queue_scroll.0.borrow();
        if let Some(size) = scroll.last_item_size {
            let height = window.pixel_snap(window.rem_size() * QUEUE_ROW_HEIGHT);
            let center = size.item.height / 2. - height * (index as f32 + 0.5);
            let y = center.clamp(-scroll.base_handle.max_offset().y, px(0.));
            self.motion.scroll_to(&scroll.base_handle, y, height);
        } else {
            drop(scroll);
            self.queue_scroll
                .scroll_to_item_strict(index, ScrollStrategy::Center);
        }
    }

    pub fn visible_queue_row(&self, index: usize, last: usize, window: &Window) -> usize {
        let height = window.pixel_snap(window.rem_size() * QUEUE_ROW_HEIGHT);
        scrollbar::visible_row(
            &self.queue_scroll.0.borrow().base_handle,
            index,
            height,
            last,
        )
    }

    pub fn queue(&self, state: &Playback, cx: &mut Context<Self>) -> Div {
        let owner = cx.weak_entity();
        let list = uniform_list(
            "queue-tracks",
            state.queue.len() + 1,
            move |range, _, app| {
                let Some(entity) = owner.upgrade() else {
                    return Vec::new();
                };
                let player = entity.read(app);
                let Screen::Player(state) = &player.screen else {
                    return Vec::new();
                };
                state
                    .tracks()
                    .enumerate()
                    .skip(range.start)
                    .take(range.len())
                    .map(|(index, track)| {
                        player.queue_row(track, index, state.index == index, owner.clone())
                    })
                    .collect()
            },
        )
        .track_scroll(&self.queue_scroll)
        .pr(px(GUTTER))
        .size_full();
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(list)
            .child(scrollbar(
                "queue-scrollbar",
                &self.queue_scroll.0.borrow().base_handle,
                rgb(self.theme.style().text),
            ))
    }

    fn queue_row(
        &self,
        track: &Track,
        index: usize,
        playing: bool,
        owner: gpui::WeakEntity<Self>,
    ) -> Stateful<Div> {
        let style = self.theme.style();
        let active = style.active;
        div()
            .id(("track", index))
            .flex()
            .items_center()
            .w_full()
            .h(rems(QUEUE_ROW_HEIGHT))
            .flex_none()
            .px_4()
            .gap_2()
            .border_2()
            .border_color(rgb(style.active).opacity(self.motion.highlight(Focus::Queue(index))))
            .when(playing, |d| d.bg(rgb(self.theme.selection())))
            .text_color(rgb(if playing { style.active } else { style.text }))
            .text_sm()
            .font_weight(if playing {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .when_some(track.play(), |d, control| {
                let owner = owner.clone();
                d.cursor_pointer()
                    .hover(|d| d.text_color(rgb(active)))
                    .on_click(move |_, _, app| {
                        let _ = owner.update(app, |player, cx| {
                            player.queue_focus = None;
                            player.request(Action::Control(control.clone()), cx);
                        });
                    })
            })
            .child(div().w(rems(3.25)).font_family(style.clock).child(format!(
                "{} {:02}",
                if playing { "▶" } else { "  " },
                index + 1
            )))
            .child(self.cover(track.thumbnail(), 32., owner))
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
                    .text_color(rgb(style.secondary))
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
                    .font_family(style.clock)
                    .child(time(track.duration_ms.map(DurationMs::into_inner))),
            )
    }
}
