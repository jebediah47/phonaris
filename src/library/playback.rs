use super::*;
use soloist::SpotifyUri;

#[derive(Default)]
pub(crate) struct NowPlaying {
    track: Option<SpotifyUri>,
    order: spotify::TrackOrder,
    lookup: Option<gpui::Task<()>>,
    pub liked: Option<bool>,
    pub position: Option<(usize, usize)>,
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
            .take_if(|order| order.source.as_ref() == context && order.position(track).is_some());
        let starting = pending.is_some();
        if let Some(order) = pending {
            now.order = order;
        }
        // Explicit URI queues (Liked Songs and shuffle) have no Spotify context.
        let source = if context.is_none()
            && now.order.source.is_none()
            && now.order.position(track).is_some()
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
        }
        now.track = track.cloned();
        now.lookup = None;
        now.position = now.order.position(track);
        now.liked = None;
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
        let Some(cached) = self.library.access.clone() else {
            return;
        };
        let source = source
            .filter(|_| now.position.is_none() && !now.order.complete())
            .cloned();
        let track = track.clone();
        now.lookup = Some(cx.spawn(async move |owner, cx| {
            let Ok(tokens) = access(Some(cached), cx).await else {
                return;
            };
            let _ = owner.update(cx, |p, _| p.library.access = Some(tokens.clone()));
            if track.starts_with("spotify:track:")
                && let Ok(saved) = spotify::is_saved(&tokens.access, &track).await
            {
                let _ = owner.update(cx, |p, cx| {
                    p.library.now.liked = Some(saved);
                    cx.notify();
                });
            }
            let Some(source) = source else { return };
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
                    now.position.is_none() && !now.order.complete()
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        }));
    }
}
