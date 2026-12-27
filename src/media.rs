use crate::{APP_ID, Action, Context, Player, Screen};
use soloist::{Control, Playback, PlaybackStatus};
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback};

pub struct MediaKeys(MediaControls);

impl MediaKeys {
    pub fn attach(cx: &mut Context<Player>) -> Option<Self> {
        let (sender, events) = async_channel::bounded(1);
        let mut controls = MediaControls::new(souvlaki::PlatformConfig {
            display_name: "Phonaris",
            dbus_name: APP_ID,
            hwnd: None,
        })
        .inspect_err(|error| eprintln!("Could not initialize media keys: {error:?}"))
        .ok()?;
        controls
            .attach(move |event| {
                if matches!(
                    event,
                    MediaControlEvent::Play
                        | MediaControlEvent::Pause
                        | MediaControlEvent::Toggle
                        | MediaControlEvent::Next
                        | MediaControlEvent::Previous
                ) {
                    let _ = sender.try_send(event);
                }
            })
            .inspect_err(|error| eprintln!("Could not listen for media keys: {error:?}"))
            .ok()?;
        cx.spawn(async move |owner, cx| {
            while let Ok(event) = events.recv().await {
                if owner
                    .update(cx, |p, cx| p.media_control(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Some(Self(controls))
    }

    pub fn sync(&mut self, previous: Option<&Playback>, state: &Playback) {
        let track_changed = previous.is_none_or(|old| old.track != state.track);
        if track_changed {
            let track = &state.track;
            let _ = self.0.set_metadata(MediaMetadata {
                title: track.title.as_ref().map(|title| title.as_str()),
                album: track.album.as_ref().map(|album| album.as_str()),
                artist: track.artist.as_ref().map(|artist| artist.as_str()),
                ..Default::default()
            });
        }
        if previous.is_none_or(|old| old.status != state.status) {
            let playback = match state.status {
                PlaybackStatus::Idle => MediaPlayback::Stopped,
                PlaybackStatus::Playing => MediaPlayback::Playing { progress: None },
                PlaybackStatus::Paused | PlaybackStatus::Buffering => {
                    MediaPlayback::Paused { progress: None }
                }
            };
            let _ = self.0.set_playback(playback);
        }
    }
}

impl Drop for MediaKeys {
    fn drop(&mut self) {
        let _ = self.0.set_playback(MediaPlayback::Stopped);
        let _ = self.0.set_metadata(MediaMetadata::default());
    }
}

pub fn keyboard_event(key: &str) -> Option<MediaControlEvent> {
    Some(match key {
        "xf86audioplay" | "XF86AudioPlay" => MediaControlEvent::Toggle,
        "xf86audiopause" | "XF86AudioPause" => MediaControlEvent::Pause,
        "xf86audionext" | "XF86AudioNext" => MediaControlEvent::Next,
        "xf86audioprev" | "XF86AudioPrev" => MediaControlEvent::Previous,
        _ => return None,
    })
}

impl Player {
    pub fn media_control(&mut self, event: MediaControlEvent, cx: &mut Context<Self>) {
        let Screen::Player(state) = &self.screen else {
            return;
        };
        let control = match event {
            MediaControlEvent::Toggle => Self::toggle(state),
            MediaControlEvent::Play => Control::Play,
            MediaControlEvent::Pause => Control::Pause,
            MediaControlEvent::Next => Control::Next,
            MediaControlEvent::Previous => Control::Previous,
            _ => return,
        };
        self.request(Action::Control(control), cx);
    }
}

#[test]
fn keyboard_media_keys_map_to_playback_events() {
    for (key, event) in [
        ("xf86audioplay", MediaControlEvent::Toggle),
        ("xf86audiopause", MediaControlEvent::Pause),
        ("xf86audionext", MediaControlEvent::Next),
        ("xf86audioprev", MediaControlEvent::Previous),
    ] {
        assert_eq!(keyboard_event(key), Some(event));
    }
    assert_eq!(keyboard_event("n"), None);
}
