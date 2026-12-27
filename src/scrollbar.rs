use gpui::{
    Bounds, CursorStyle, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Rgba, ScrollHandle, Styled, canvas, fill, point, px, size,
};

pub const GUTTER: f32 = 12.;

fn set_offset(handle: &ScrollHandle, y: Pixels) {
    handle.set_offset(point(handle.offset().x, y));
}

#[derive(Clone, Copy)]
struct Thumb {
    start: Pixels,
    length: Pixels,
    travel: Pixels,
    excess: Pixels,
}

impl Thumb {
    fn new(track: Pixels, viewport: Pixels, excess: Pixels, offset: Pixels) -> Option<Self> {
        if track <= px(0.) || viewport <= px(0.) || excess <= px(0.) {
            return None;
        }
        let length = (track * (viewport / (viewport + excess))).max(px(24.).min(track / 2.));
        let travel = track - length;
        (travel > px(0.)).then_some(Self {
            start: travel * (-offset / excess).clamp(0., 1.),
            length,
            travel,
            excess,
        })
    }

    fn offset(self, position: Pixels, grab: Pixels) -> Pixels {
        -self.excess * ((position - grab) / self.travel).clamp(0., 1.)
    }
}

pub fn scrollbar(id: &'static str, handle: &ScrollHandle, color: Rgba) -> impl gpui::IntoElement {
    let handle = handle.clone();
    canvas(
        move |bounds, window, cx| {
            // This sibling is laid out after the scroll viewport has measured its content.
            let track = Bounds::new(
                point(bounds.right() - px(GUTTER), bounds.top()),
                size(px(GUTTER), bounds.size.height),
            );
            let thumb = Thumb::new(
                track.size.height,
                handle.bounds().size.height,
                handle.max_offset().y,
                handle.offset().y,
            )?;
            let hitbox = window.insert_hitbox(track, HitboxBehavior::BlockMouseExceptScroll);
            let drag = window.use_keyed_state(id, cx, |_, _| None::<Pixels>);
            Some((track, thumb, hitbox, handle, drag))
        },
        move |_, state, window, cx| {
            let Some((track, thumb, hitbox, handle, drag)) = state else {
                return;
            };
            let rail = Bounds::new(
                point(track.left() + px(3.), track.top()),
                size(px(6.), track.size.height),
            );
            let origin = track.top();
            let thumb_bounds = Bounds::new(
                point(rail.left(), rail.top() + thumb.start),
                size(rail.size.width, thumb.length),
            );
            let active = drag.read(cx).is_some() || hitbox.is_hovered(window);
            window.paint_quad(fill(rail, color.opacity(0.15)).corner_radii(px(3.)));
            window.paint_quad(
                fill(thumb_bounds, color.opacity(if active { 0.9 } else { 0.6 }))
                    .corner_radii(px(3.)),
            );
            window.set_cursor_style(CursorStyle::PointingHand, &hitbox);

            let press_drag = drag.clone();
            let press_handle = handle.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.bubble()
                    && event.button == MouseButton::Left
                    && hitbox.is_hovered_at(event.position, window)
                {
                    let position = event.position.y - origin;
                    let on_thumb = (thumb.start..=thumb.start + thumb.length).contains(&position);
                    let grab = if on_thumb {
                        position - thumb.start
                    } else {
                        thumb.length / 2.
                    };
                    press_drag.update(cx, |drag, _| *drag = Some(grab));
                    if !on_thumb {
                        set_offset(&press_handle, thumb.offset(position, grab));
                    }
                    cx.stop_propagation();
                    window.refresh();
                }
            });
            let move_drag = drag.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase.bubble()
                    && let Some(grab) = *move_drag.read(cx)
                {
                    if event.dragging() {
                        set_offset(&handle, thumb.offset(event.position.y - origin, grab));
                        cx.stop_propagation();
                    } else {
                        move_drag.update(cx, |drag, _| *drag = None);
                    }
                    window.refresh();
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase.bubble() && event.button == MouseButton::Left && drag.read(cx).is_some() {
                    drag.update(cx, |drag, _| *drag = None);
                    cx.stop_propagation();
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

pub fn visible_row(handle: &ScrollHandle, row: usize, height: Pixels, last: usize) -> usize {
    visible_row_in(
        -handle.offset().y,
        handle.bounds().size.height,
        row,
        height,
        last,
    )
}

fn visible_row_in(top: Pixels, viewport: Pixels, row: usize, height: Pixels, last: usize) -> usize {
    if height <= px(0.) || viewport <= px(0.) {
        return row.min(last);
    }
    let first = (top / height).ceil() as usize;
    let limit = ((top + viewport) / height).floor() as usize;
    if first >= limit {
        return (((top + viewport / 2.) / height).floor() as usize).min(last);
    }
    row.clamp(first.min(last), (limit - 1).min(last))
}

#[derive(Clone, Copy)]
pub enum PageScroll {
    Start,
    End,
    Page(isize),
}

impl PageScroll {
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "home" => Some(Self::Start),
            "end" => Some(Self::End),
            "pageup" => Some(Self::Page(-1)),
            "pagedown" => Some(Self::Page(1)),
            _ => None,
        }
    }

    pub fn index(self, current: usize, page: usize, last: usize) -> usize {
        match self {
            Self::Start => 0,
            Self::End => last,
            Self::Page(direction) => current
                .saturating_add_signed(page as isize * direction)
                .min(last),
        }
    }

    pub fn apply(self, handle: &ScrollHandle) {
        let max = handle.max_offset().y;
        let offset = match self {
            Self::Start => px(0.),
            Self::End => -max,
            Self::Page(direction) => (handle.offset().y
                - handle.bounds().size.height * direction as f32)
                .clamp(-max, px(0.)),
        };
        set_offset(handle, offset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollbar_only_has_a_thumb_with_overflow() {
        assert!(Thumb::new(px(100.), px(100.), px(0.), px(0.)).is_none());
        let thumb = Thumb::new(px(100.), px(100.), px(300.), px(-150.)).expect("overflow");
        assert_eq!(thumb.length, px(25.));
        assert_eq!(thumb.start, px(37.5));
    }

    #[test]
    fn thumb_drag_preserves_the_grab_point_and_stops_at_both_ends() {
        let thumb = Thumb::new(px(100.), px(100.), px(300.), px(-150.)).expect("overflow");
        assert_eq!(thumb.offset(px(47.5), px(10.)), px(-150.));
        assert_eq!(thumb.offset(px(0.), px(10.)), px(0.));
        assert_eq!(thumb.offset(px(100.), px(10.)), px(-300.));
    }

    #[test]
    fn keyboard_selection_skips_clipped_rows_after_a_mouse_scroll() {
        let visible = |row| visible_row_in(px(47.), px(144.), row, px(48.), 9);
        assert_eq!(visible(0), 1);
        assert_eq!(visible(2), 2);
        assert_eq!(visible(3), 2);
        assert_eq!(visible_row_in(px(47.), px(24.), 0, px(48.), 9), 1);
    }
}
