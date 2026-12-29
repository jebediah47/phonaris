use super::*;
use soloist::SpotifyUri;

#[derive(Default)]
pub(crate) struct NowPlaying {
    track: Option<SpotifyUri>,
    order: spotify::TrackOrder,
    lookup: Option<gpui::Task<()>>,
    pub position: Option<(usize, usize)>,
}

impl NowPlaying {
    pub(super) fn refresh(&mut self) {
        self.track = None;
        if self.order.source.is_some() {
            self.order = Default::default();
        }
    }
}

impl Player {
    pub(crate) fn update_now_playing(&mut self, cx: &mut Context<Self>) {
        let Screen::Player(state) = &self.screen else {
            self.library.now = NowPlaying::default();
            return;
        };
        let track = state.track.uri();
        let context = state
            .playlist
            .as_ref()
            .and_then(Track::uri)
            .or(state.album_context.as_ref());
        let now = &mut self.library.now;
        let pending = self
            .library
            .started
            .take_if(|order| order.source.as_ref() == context && order.starts_with_track(track));
        let starting = pending.is_some();
        if let Some(order) = pending {
            now.order = order;
        }
        // Explicit URI queues (Liked Songs and shuffle) have no Spotify context.
        let source = if context.is_none() && now.order.source.is_none() && now.order.contains(track)
        {
            None
        } else {
            context.or(state.track.album_uri.as_ref())
        };
        if !starting && now.track.as_ref() == track && now.order.source.as_ref() == source {
            return;
        }
        if now.order.source.as_ref() != source {
            now.order = spotify::TrackOrder {
                source: source.cloned(),
                ..Default::default()
            };
        } else if !starting && now.track.is_some() && now.track.as_ref() != track {
            now.order
                .follow(now.position.map(|(i, _)| i), track, self.pending_skip);
        }
        now.track = track.cloned();
        now.lookup = None;
        now.position = now.order.position(track);
        let Some(track) = track else { return };
        if !self.library.linked {
            return;
        }
        if demo() {
            while !now.order.complete() {
                let (items, next) = spotify::demo_items(now.order.uris.len());
                now.order
                    .uris
                    .extend(items.into_iter().map(|item| item.uri));
                if next.is_none() {
                    now.order.total = Some(now.order.uris.len());
                }
            }
            now.position = now.order.position(Some(track));
            return;
        }
        let Some(source) = source
            .filter(|_| !now.order.contains(Some(track)) && !now.order.complete())
            .cloned()
        else {
            return;
        };
        let Some(cached) = self.library.access.clone() else {
            return;
        };
        now.lookup = Some(cx.spawn(async move |owner, cx| {
            let Ok(tokens) = access(Some(cached), cx).await else {
                return;
            };
            let _ = owner.update(cx, |p, _| p.library.access = Some(tokens.clone()));
            loop {
                let Ok(offset) = owner.update(cx, |p, _| p.library.now.order.uris.len()) else {
                    return;
                };
                let Ok((uris, total)) = spotify::source_page(&tokens.access, &source, offset).await
                else {
                    return;
                };
                let more = owner.update(cx, |p, cx| {
                    let now = &mut p.library.now;
                    now.order.uris.extend(uris);
                    now.order.total = Some(total);
                    now.position = now.order.position(now.track.as_ref());
                    cx.notify();
                    !now.order.contains(now.track.as_ref()) && !now.order.complete()
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        }));
    }
}

#[test]
fn refresh_keeps_the_source_of_an_explicit_queue() {
    let mut now = NowPlaying::default();
    now.order.total = Some(128);
    now.refresh();
    assert_eq!(now.order.total, Some(128));
    now.order.source = Some(SpotifyUri::try_new("spotify:playlist:test").expect("source"));
    now.refresh();
    assert_eq!(now.order.total, None);
}
