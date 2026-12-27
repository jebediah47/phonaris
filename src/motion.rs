use super::*;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Control(usize),
    Queue(usize),
    Track(usize),
}

#[derive(Default)]
pub struct Motion {
    route: Option<(Page, bool, std::mem::Discriminant<Screen>)>,
    entered: Option<Instant>,
    pub offset: f32,
    pub details_only: bool,
    direction: f32,
    scroll: Option<Scroll>,
    focus: Option<Focus>,
    previous: Option<Focus>,
    changed: Option<Instant>,
    progress: f32,
    pressed: Option<(usize, Instant)>,
    depth: f32,
    track_changed: Option<Instant>,
    displayed: Option<CoverUrl>,
    pub previous_cover: Option<CoverUrl>,
    pub track_fade: f32,
}

struct Scroll {
    handle: gpui::ScrollHandle,
    start: Instant,
    from: gpui::Pixels,
    to: gpui::Pixels,
    last: gpui::Pixels,
}

impl Motion {
    pub fn reset_playlist_scroll(&mut self, list: &gpui::UniformListScrollHandle) {
        // Remote input can leave and reenter the list before the next paint.
        self.scroll = None;
        let mut state = list.0.borrow_mut();
        state.deferred_scroll_to_item = None;
        state.base_handle.set_offset(Default::default());
    }

    pub fn scroll_to(
        &mut self,
        handle: &gpui::ScrollHandle,
        to: gpui::Pixels,
        height: gpui::Pixels,
    ) {
        let from = handle.offset().y;
        self.scroll = (from != to).then(|| Scroll {
            handle: handle.clone(),
            start: Instant::now(),
            from: from.clamp(to - height, to + height),
            to,
            last: from,
        });
    }

    pub fn route(&mut self, page: Page, queue: bool, screen: &Screen) {
        let next = (page, queue, std::mem::discriminant(screen));
        let Some(old) = self.route.replace(next) else {
            return;
        };
        if old == next {
            return;
        }
        self.details_only = matches!((old.0, page), (Page::Settings(_), Page::Settings(_)));
        self.direction = if old.1
            || matches!(
                (old.0, page),
                (Page::Settings(_) | Page::Playlist | Page::Library, _)
                    | (Page::Playing, Page::Home)
                    | (Page::Setup, Page::ChooseTheme)
                    | (_, Page::Welcome)
            ) {
            -1.
        } else {
            1.
        };
        self.entered = Some(Instant::now());
        self.previous_cover = None;
        self.scroll = None;
        self.pressed = None;
        self.focus = None;
        self.previous = None;
    }

    pub fn queue_position(&self, first: impl Fn(usize) -> usize, focus: usize) -> f32 {
        let target = first(focus) as f32;
        let Some(Focus::Queue(old)) = self.previous else {
            return target;
        };
        let distance = first(old) as f32 - target;
        target + distance.clamp(-1., 1.) * (1. - self.progress).powi(3)
    }

    pub fn change_track(&mut self, old: &Track, new: &Track) {
        if old.uri() == new.uri()
            && (old.uri().is_some() || (old.title == new.title && old.artist == new.artist))
        {
            return;
        }
        self.track_changed = Some(Instant::now());
    }

    pub fn album(&mut self, url: Option<&CoverUrl>, covers: &HashMap<CoverUrl, artwork::Cover>) {
        let Some(url) = url else {
            self.displayed = None;
            self.previous_cover = None;
            return;
        };
        match covers.get(url) {
            Some(artwork::Cover::Ready(..)) => {
                if self.displayed.as_ref() != Some(url) {
                    self.previous_cover = self.displayed.replace(url.clone());
                } else if self.previous_cover == self.displayed {
                    self.previous_cover = None;
                }
            }
            Some(artwork::Cover::Failed(_)) => {
                self.displayed = None;
                self.previous_cover = None;
            }
            _ => self.previous_cover = self.displayed.clone(),
        }
    }

    pub fn press(&mut self, id: usize) {
        self.pressed = Some((id, Instant::now()));
    }

    pub fn update(&mut self, focus: Option<Focus>, window: &Window, cx: &App) {
        let now = Instant::now();
        if self.focus != focus {
            self.previous = self.focus;
            self.focus = focus;
            self.changed = Some(now);
        }
        let animate = window.is_visible() && !cx.reduce_motion();
        self.track_fade = self.track_changed.filter(|_| animate).map_or(0., |start| {
            let time = (now.duration_since(start).as_secs_f32() / 0.3).min(1.);
            1. - gpui::ease_in_out(time)
        });
        if self.track_fade == 0. {
            self.track_changed = None;
        }
        self.offset = self.entered.filter(|_| animate).map_or(0., |start| {
            let duration = if self.details_only { 0.18 } else { 0.22 };
            let time = now.duration_since(start).as_secs_f32() / duration;
            self.direction * (1. - time).max(0.).powi(3)
        });
        if let Some(scroll) = &mut self.scroll {
            let mut offset = scroll.handle.offset();
            let time = now.duration_since(scroll.start).as_secs_f32() / 0.18;
            if offset.y != scroll.last || !matches!(focus, Some(Focus::Track(_))) {
                // Wheel input takes over from keyboard scrolling.
                self.scroll = None;
            } else if !animate || time >= 1. {
                offset.y = scroll.to;
                scroll.handle.set_offset(offset);
                self.scroll = None;
            } else {
                offset.y = scroll.to + (scroll.from - scroll.to) * (1. - time).powi(3);
                scroll.last = offset.y;
                scroll.handle.set_offset(offset);
            }
        }
        self.progress = self.changed.filter(|_| animate).map_or(1., |start| {
            (now.duration_since(start).as_secs_f32() / 0.14).min(1.)
        });
        if let Some((_, start)) = self.pressed {
            let time = now.duration_since(start).as_secs_f32() / 0.1;
            if animate && time < 1. {
                self.depth = gpui::bounce(gpui::ease_in_out)(time);
            } else {
                self.pressed = None;
            }
        }
        if self.progress < 1.
            || self.pressed.is_some()
            || self.track_fade > 0.
            || self.offset != 0.
            || self.scroll.is_some()
        {
            window.request_animation_frame();
        }
    }

    pub fn depth(&self, id: usize) -> f32 {
        if self.pressed.is_some_and(|(key, _)| key == id) {
            self.depth
        } else {
            0.
        }
    }

    pub fn highlight(&self, item: Focus) -> f32 {
        // Keep the new target readable even during rapid remote repeats.
        let fade = 0.4 * (1. - self.progress).powi(2);
        if self.focus == Some(item) {
            1. - fade
        } else if self.previous == Some(item) {
            fade
        } else {
            0.
        }
    }
}

#[test]
fn reentering_a_playlist_cancels_pending_scrolls_before_paint() {
    let mut motion = Motion::default();
    let list = gpui::UniformListScrollHandle::default();
    let handle = list.0.borrow().base_handle.clone();
    handle.set_offset(gpui::point(px(0.), px(-128.)));
    motion.scroll_to(&handle, px(-603.), px(64.));
    list.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);

    motion.reset_playlist_scroll(&list);
    assert!(motion.scroll.is_none());
    assert!(list.0.borrow().deferred_scroll_to_item.is_none());
    assert_eq!(handle.offset().y, px(0.));
}

#[test]
fn focus_is_immediate_and_releases_the_old_target() {
    let mut motion = Motion {
        focus: Some(Focus::Track(2)),
        previous: Some(Focus::Track(1)),
        ..Default::default()
    };
    assert!(motion.highlight(Focus::Track(2)) > motion.highlight(Focus::Track(1)));
    assert_eq!(motion.highlight(Focus::Control(2)), 0.);
    motion.progress = 1.;
    assert_eq!(motion.highlight(Focus::Track(1)), 0.);
    assert_eq!(motion.highlight(Focus::Track(2)), 1.);
}

#[test]
fn queue_scroll_is_bounded_even_when_remote_input_skips_rows() {
    let mut motion = Motion {
        previous: Some(Focus::Queue(1)),
        ..Default::default()
    };
    let start = |i: usize| i.saturating_sub(2);
    assert_eq!(motion.queue_position(start, 8), 5.);
    motion.progress = 1.;
    assert_eq!(motion.queue_position(start, 8), 6.);
}

#[test]
fn playback_refresh_does_not_restart_page_entry() {
    let mut motion = Motion::default();
    motion.route(Page::Playing, false, &Screen::Checking);
    motion.route(Page::Playing, true, &Screen::Checking);
    assert!(motion.entered.is_some());
    motion.entered = None;
    motion.route(Page::Playing, true, &Screen::Checking);
    assert!(motion.entered.is_none());
}

#[test]
fn track_changes_ignore_progress_and_late_artwork() {
    let mut motion = Motion::default();
    let mut orbit = Track::default();
    orbit.title = Some(soloist::TrackTitle::try_new("Orbit").expect("title"));
    orbit.cover = Some(CoverUrl::try_new("https://i.scdn.co/image/demo").expect("cover"));
    let mut updated = orbit.clone();
    updated.cover = None;
    motion.change_track(&orbit, &updated);
    assert!(motion.track_changed.is_none());
    motion.change_track(&orbit, &Track::default());
    assert!(motion.track_changed.is_some());
}

#[test]
fn album_waits_for_the_requested_image_and_skips_late_downloads() {
    let mut motion = Motion::default();
    let mut covers = HashMap::new();
    let image = || {
        artwork::Cover::Ready(
            Arc::new(gpui::RenderImage::new(Vec::new())),
            std::time::SystemTime::now(),
        )
    };
    let first = CoverUrl::try_new("https://i.scdn.co/image/first").expect("cover");
    let skipped = CoverUrl::try_new("https://i.scdn.co/image/skipped").expect("cover");
    let next = CoverUrl::try_new("https://i.scdn.co/image/next").expect("cover");
    covers.insert(first.clone(), image());
    motion.album(Some(&first), &covers);
    motion.album(Some(&skipped), &covers);
    covers.insert(skipped, image());
    motion.album(Some(&next), &covers);
    assert_eq!(motion.displayed.as_ref(), Some(&first));
    covers.insert(next.clone(), image());
    motion.album(Some(&next), &covers);
    assert_eq!(motion.previous_cover, Some(first));
    assert_eq!(motion.displayed, Some(next));
}
