use super::{Control, Error, Playback, Track, domain::*};
use async_io::Async;
use async_tungstenite::{WebSocketStream, client_async, tungstenite::Message};
use futures_lite::StreamExt;
use serde::{Deserialize, Serialize};

use std::{
    env, fs,
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    time::{Instant, SystemTime},
};

fn data_dir() -> Result<PathBuf, Error> {
    if let Some(dir) = env::var_os("PHONARIS_DEMO") {
        return Ok(dir.into());
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(dir) = env::var_os("STATE_DIRECTORY").filter(|d| !d.is_empty()) {
            return Ok(dir.into());
        }
        if let Some(dir) = env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()) {
            return Ok(PathBuf::from(dir).join("soloist"));
        }
    }
    let home = PathBuf::from(env::var_os("HOME").ok_or(Error::Offline)?);
    Ok(home.join(if cfg!(target_os = "macos") {
        "Library/Application Support/soloist"
    } else {
        ".local/share/soloist"
    }))
}

#[nutype::nutype(validate(greater = 0), derive(FromStr))]
struct ReceiverPort(u16);

fn endpoint(dir: &Path) -> Result<SocketAddr, Error> {
    let read = |file: &str| fs::read_to_string(dir.join(file)).map_err(|_| Error::Offline);
    let ip = read("ws.addr")?
        .trim()
        .parse()
        .map_err(|_| Error::Offline)?;
    let port: ReceiverPort = read("ws.port")?
        .trim()
        .parse()
        .map_err(|_| Error::Offline)?;
    let addr = SocketAddr::new(ip, port.into_inner());
    if !addr.ip().is_loopback() {
        return Err(Error::Offline);
    }
    Ok(addr)
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Command {
    Play,
    Pause,
    SkipNext,
    SkipPrev,
    Seek,
    SetVolume,
    GetState,
    GetQueue,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Request<'a> {
    Command {
        command: Command,
        #[serde(skip_serializing_if = "Option::is_none")]
        position_ms: Option<PositionMs>,
        #[serde(skip_serializing_if = "Option::is_none")]
        uri: Option<&'a SpotifyUri>,
        #[serde(skip_serializing_if = "Option::is_none")]
        volume: Option<Volume>,
    },
}

#[derive(Deserialize)]
struct Position {
    position_ms: PositionMs,
    timestamp_ms: Option<TimestampMs>,
    speed: Option<PlaybackSpeed>,
}

#[derive(Deserialize)]
struct AudioQuality {
    #[serde(default)]
    tier: Quality,
    source_bit_depth: Option<SourceBitDepth>,
}

#[derive(Deserialize)]
pub(super) struct Snapshot {
    status: PlaybackStatus,
    item: Option<Track>,
    context: Option<serde_json::Value>,
    audio_quality: Option<serde_json::Value>,
    position: Option<Position>,
    volume: Option<Volume>,
}

fn playback_context(value: Option<serde_json::Value>) -> (Option<Track>, Option<SpotifyUri>) {
    let context = value.and_then(|c| Track::try_from(c).ok());
    let album = context
        .as_ref()
        .and_then(Track::uri)
        .filter(|uri| uri.starts_with("spotify:album:"))
        .cloned();
    (context.filter(Track::is_playlist), album)
}

impl Snapshot {
    pub(super) fn playback(self) -> Playback {
        let audio = self
            .audio_quality
            .and_then(|value| AudioQuality::deserialize(value).ok());
        let (playlist, album_context) = playback_context(self.context);
        let mut state = Playback {
            active_device: None,
            status: self.status,
            quality: audio.as_ref().map(|q| q.tier).unwrap_or_default(),
            source_bit_depth: audio
                .filter(|q| q.tier == Quality::Lossless)
                .and_then(|q| q.source_bit_depth),
            album_context,
            playlist,
            track: self.item.unwrap_or_default(),
            position_ms: None,
            position_at: Instant::now(),
            speed: PlaybackSpeed::STOPPED,
            volume: self.volume,
            queue: vec![],
            index: 0,
        };
        if let Some(pos) = self.position {
            pos.apply(&mut state);
        }
        state
    }
}

impl Position {
    fn apply(self, state: &mut Playback) {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        state.speed = self
            .speed
            .unwrap_or(if state.status == PlaybackStatus::Playing {
                PlaybackSpeed::NORMAL
            } else {
                PlaybackSpeed::STOPPED
            });
        let age = now.saturating_sub(
            self.timestamp_ms
                .map(TimestampMs::into_inner)
                .unwrap_or(now),
        );
        state.position_ms = Some(self.position_ms.advance(age as f64, state.speed));
        state.position_at = Instant::now();
    }
}

#[derive(Deserialize)]
struct Entry {
    item: Track,
}

#[derive(Deserialize)]
pub(super) struct Queue {
    #[serde(default)]
    previous: Vec<Entry>,
    #[serde(default)]
    upcoming: Vec<Entry>,
}

impl Queue {
    pub(super) fn apply(self, state: &mut Playback) {
        state.index = self.previous.len();
        state.queue = self
            .previous
            .into_iter()
            .rev()
            .chain(self.upcoming)
            .map(|e| e.item)
            .collect();
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Event {
    AuthState {
        logged_in: bool,
        #[serde(default)]
        is_active: bool,
        device_name: Option<String>,
    },
    DeviceChanged {
        is_active: bool,
        device_name: Option<String>,
    },
    PlaybackState(Box<Snapshot>),
    QueueChanged(Queue),
    ContextChanged {
        context: Option<serde_json::Value>,
    },
    VolumeChanged {
        volume: Volume,
    },
    PositionSync {
        position: Position,
    },
    CommandResult {
        command: Command,
    },
    Error {
        message: Option<String>,
    },
    #[serde(other)]
    Other,
}

pub(super) struct Connection {
    stream: WebSocketStream<Async<TcpStream>>,
    logged_in: bool,
    state: Option<Playback>,
    active_device: Option<String>,
}

impl Connection {
    pub(super) fn latest(&self) -> Option<&Playback> {
        self.state.as_ref()
    }

    pub(super) async fn connect() -> Result<Self, Error> {
        Self::open(endpoint(&data_dir()?)?).await
    }

    async fn open(addr: SocketAddr) -> Result<Self, Error> {
        let tcp = Async::<TcpStream>::connect(addr)
            .await
            .map_err(|_| Error::Offline)?;
        let (stream, _) = client_async(format!("ws://{addr}/"), tcp)
            .await
            .map_err(|_| Error::Offline)?;
        Ok(Self {
            stream,
            logged_in: false,
            state: None,
            active_device: None,
        })
    }

    async fn send(
        &mut self,
        command: Command,
        position_ms: Option<PositionMs>,
        uri: Option<&SpotifyUri>,
        volume: Option<Volume>,
    ) -> Result<(), Error> {
        let json = serde_json::to_string(&Request::Command {
            command,
            position_ms,
            uri,
            volume,
        })
        .map_err(|_| Error::InvalidResponse)?;
        self.stream
            .send(Message::Text(json.into()))
            .await
            .map_err(|_| Error::Offline)
    }

    async fn receive(&mut self) -> Result<Event, Error> {
        loop {
            match self.stream.next().await {
                Some(Ok(Message::Text(text))) => {
                    let event = serde_json::from_str(&text).map_err(|_| Error::InvalidResponse)?;
                    match &event {
                        Event::AuthState {
                            logged_in: false, ..
                        } => {
                            self.logged_in = false;
                            self.state = None;
                            self.active_device = None;
                            return Err(Error::Rejected);
                        }
                        Event::AuthState {
                            is_active,
                            device_name,
                            ..
                        } => {
                            self.logged_in = true;
                            self.active_device = device_name.clone().filter(|_| *is_active);
                        }
                        Event::DeviceChanged {
                            is_active,
                            device_name,
                        } => {
                            self.active_device = device_name.clone().filter(|_| *is_active);
                        }
                        Event::Error { message }
                            if message.as_deref() == Some("command requires authentication") =>
                        {
                            return Err(Error::Rejected);
                        }
                        Event::Error { .. } => return Err(Error::CommandFailed),
                        _ => {}
                    }
                    return Ok(event);
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                _ => return Err(Error::Offline),
            }
        }
    }

    fn apply(&mut self, event: Event) -> bool {
        if let Event::PlaybackState(snapshot) = event {
            let mut state = snapshot.playback();
            state.active_device.clone_from(&self.active_device);
            if let Some(old) = self.state.take() {
                state.queue = old.queue;
                state.index = old.index;
            }
            self.state = Some(state);
            return true;
        }
        let Some(state) = &mut self.state else {
            return false;
        };
        match event {
            Event::QueueChanged(queue) => queue.apply(state),
            Event::ContextChanged { context } => {
                (state.playlist, state.album_context) = playback_context(context)
            }
            Event::PositionSync { position } => position.apply(state),
            Event::VolumeChanged { volume } => state.volume = Some(volume),
            Event::DeviceChanged { .. } => state.active_device.clone_from(&self.active_device),
            _ => return false,
        }
        true
    }

    pub(super) async fn next_update(&mut self) -> Result<Option<Playback>, Error> {
        loop {
            let event = self.receive().await?;
            if matches!(
                event,
                Event::AuthState {
                    logged_in: true,
                    ..
                }
            ) {
                return Ok(None);
            }
            if self.apply(event) {
                return Ok(self.state.clone());
            }
        }
    }

    async fn control(&mut self, control: Control) -> Result<(), Error> {
        let (command, position, uri, volume) = match control {
            Control::SetVolume(v) => (Command::SetVolume, None, None, Some(v)),
            Control::Previous => (Command::SkipPrev, None, None, None),
            Control::Next => (Command::SkipNext, None, None, None),
            Control::Pause => (Command::Pause, None, None, None),
            Control::Play => (Command::Play, None, None, None),
            Control::Seek(ms) => (Command::Seek, Some(ms), None, None),
            Control::QueueItem(uri) => (Command::Play, None, Some(uri), None),
        };
        self.send(command, position, uri.as_ref(), volume).await?;
        loop {
            let event = self.receive().await?;
            if matches!(&event,Event::CommandResult{command:name} if *name==command) {
                return Ok(());
            }
            self.apply(event);
        }
    }

    pub(super) async fn refresh(
        &mut self,
        control: Option<Control>,
        fresh: bool,
    ) -> Result<Playback, Error> {
        if fresh {
            while !self.logged_in {
                self.receive().await?;
            }
        }
        if !self.logged_in {
            return Err(Error::Rejected);
        }
        let request_state = !fresh || control.is_some();
        if let Some(control) = control {
            self.control(control).await?;
        }
        if request_state {
            self.send(Command::GetState, None, None, None).await?;
        }
        loop {
            let event = self.receive().await?;
            let snapshot = matches!(event, Event::PlaybackState(_));
            self.apply(event);
            if snapshot {
                break;
            }
        }
        self.send(Command::GetQueue, None, None, None).await?;
        loop {
            let event = self.receive().await?;
            let queue = matches!(event, Event::QueueChanged(_));
            self.apply(event);
            if queue {
                return self.state.clone().ok_or(Error::InvalidResponse);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_tungstenite::tungstenite::accept;
    use futures_lite::future::block_on;
    use serde_json::{Value, json};
    use std::{net::TcpListener, sync::mpsc, thread, time::Duration};

    #[test]
    fn reads_quality_context_and_only_spotify_artwork() {
        let state:Snapshot=serde_json::from_value(json!({"status":"playing","audio_quality":{"tier":"very_high"},
            "context":{"uri":"spotify:playlist:abc"},
            "item":{"decorations":{"visual_identity":{"cover":[{"url":"http://localhost/private"},{"url":"https://i.scdn.co/image/abc"}]}}}
        })).expect("snapshot");
        let playback = state.playback();
        assert_eq!(playback.quality, Quality::VeryHigh);
        assert!(playback.playlist.is_some());
        assert_eq!(
            playback.track.cover.expect("cover").as_str(),
            "https://i.scdn.co/image/abc"
        );
    }

    #[test]
    fn album_context_is_distinct_from_the_items_parent_and_the_playlist_shelf() {
        let snapshot: Snapshot = serde_json::from_value(json!({
            "status":"playing", "context":{"uri":"spotify:album:compilation"},
            "item":{"decorations":{"parent":{"entity":{"uri":"spotify:album:original"}}}}
        }))
        .expect("snapshot");
        let state = snapshot.playback();
        assert_eq!(
            state.album_context.as_deref().map(String::as_str),
            Some("spotify:album:compilation")
        );
        assert_eq!(
            state.track.album_uri.as_deref().map(String::as_str),
            Some("spotify:album:original")
        );
        assert!(state.playlist.is_none());
    }

    #[test]
    fn prefers_largest_valid_cover_regardless_of_order() {
        let mut covers = vec![
            json!({"size":"small","url":"https://i.scdn.co/image/thumb"}),
            json!({"size":"xlarge","url":"https://i.scdn.co/image/full"}),
            json!({"size":"large","url":"https://i.scdn.co/image/medium"}),
            json!({"size":"xlarge","url":"https://example.org/image/bad"}),
        ];
        let best = |images: &[Value]| {
            Track::try_from(json!({"decorations":{"visual_identity":{"cover": images}}}))
                .expect("track")
                .cover
                .expect("cover")
        };
        assert_eq!(best(&covers).as_str(), "https://i.scdn.co/image/full");
        covers.reverse();
        assert_eq!(best(&covers).as_str(), "https://i.scdn.co/image/full");
        covers.remove(2);
        assert_eq!(best(&covers).as_str(), "https://i.scdn.co/image/medium");
    }

    #[test]
    fn a_track_thumbnail_does_not_replace_the_full_album_cover() {
        let track = Track::try_from(json!({"decorations":{
            "visual_identity":{"cover":[
                {"size":"small","url":"https://i.scdn.co/image/thumb"}
            ]},
            "parent":{"entity":{"decorations":{"visual_identity":{"cover":[
                {"size":"xlarge","url":"https://i.scdn.co/image/full"}
            ]}}}}
        }}))
        .expect("track");
        assert_eq!(
            track.thumbnail().expect("thumbnail").as_str(),
            "https://i.scdn.co/image/thumb"
        );
        assert_eq!(
            track.cover.expect("full cover").as_str(),
            "https://i.scdn.co/image/full"
        );
    }

    #[test]
    fn quality_changes_without_a_track_change() {
        let snapshot = |audio: Value| {
            serde_json::from_value::<Snapshot>(json!({"status":"playing","audio_quality":audio}))
                .expect("snapshot")
                .playback()
        };
        let lossless = snapshot(json!({"tier":"lossless","source_bit_depth":24}));
        assert_eq!(lossless.quality, Quality::Lossless);
        assert_eq!(
            lossless.source_bit_depth.map(SourceBitDepth::into_inner),
            Some(24)
        );
        let high = snapshot(json!({"tier":"high","source_bit_depth":24}));
        assert_eq!(high.source_bit_depth, None);
        for unknown in [Value::Null, json!({"tier":"future"}), json!({"tier":1})] {
            assert_eq!(snapshot(unknown).quality, Quality::Unknown);
        }
    }

    #[test]
    fn validates_known_fields_and_tolerates_extensions() {
        for value in [
            json!({"type":"volume_changed","volume":101}),
            json!({"type":"playback_state","status":"playing","volume":-1}),
            json!({"type":"position_sync","position":{"position_ms":"12"}}),
            json!({"type":"auth_state"}),
            json!({"type":"playback_state","status":"unknown"}),
            json!({"type":"playback_state","status":"idle","item":42}),
            json!({"type":"position_sync","position":{"position_ms":-1}}),
            json!({"type":"position_sync","position":{"position_ms":0,"timestamp_ms":-1}}),
            json!({"type":"position_sync","position":{"position_ms":0,"speed":-0.1}}),
            json!({"type":"queue_changed","upcoming":[{}]}),
        ] {
            assert!(serde_json::from_value::<Event>(value).is_err());
        }
        assert!(matches!(
            serde_json::from_value::<Event>(json!({"type":"future_event"})),
            Ok(Event::Other)
        ));
        assert!(
            serde_json::from_value::<Event>(
                json!({"type":"volume_changed","volume":100,"extra":42})
            )
            .is_ok()
        );
    }

    #[test]
    fn optional_metadata_is_validated_independently() {
        let track: Track = serde_json::from_value(json!({
            "uri":"spotify:track:",
            "decorations":{
                "identity":{"name":"   "},
                "playback":{"duration_ms":0},
                "creators":[{"entity":{"decorations":{"identity":{"name":"  "}}}},
                            {"entity":{"decorations":{"identity":{"name":"  Trio "}}}}],
                "parent":{"entity":{"decorations":{"identity":{"name":"  Sky  "}}}}
            }
        }))
        .expect("metadata");
        assert!(track.play().is_none());
        assert_eq!(track.title, None);
        assert_eq!(track.duration_ms, None);
        assert_eq!(track.album.expect("album").into_inner(), "Sky");
        assert_eq!(track.artist.expect("artist").into_inner(), "Trio");
    }

    #[test]
    fn restricts_discovery_to_local_addresses() {
        let dir = tempfile::tempdir().expect("fixture");
        fs::write(dir.path().join("ws.addr"), "127.0.0.1").expect("address");
        for port in ["0", "65536", "-1"] {
            fs::write(dir.path().join("ws.port"), port).expect("port");
            assert!(endpoint(dir.path()).is_err());
        }
        fs::write(dir.path().join("ws.port"), "9000").expect("port");
        for (ip, ok) in [
            ("127.0.0.1", true),
            ("::1", true),
            ("0.0.0.0", false),
            ("192.0.2.1", false),
        ] {
            fs::write(dir.path().join("ws.addr"), ip).expect("address");
            assert_eq!(endpoint(dir.path()).is_ok(), ok);
        }
    }

    #[test]
    fn one_connection_handles_commands_broadcasts_and_disconnect() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback");
        let addr = listener.local_addr().expect("address");
        let (pair, pairing) = mpsc::channel();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().expect("client");
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .expect("timeout");
            let mut socket = accept(stream).expect("upgrade");
            macro_rules! send {
                ($event:expr) => {
                    socket
                        .send(Message::Text($event.to_string().into()))
                        .expect("send")
                };
            }
            macro_rules! expect_command {
                ($command:expr) => {
                    assert_eq!(
                        serde_json::from_str::<Value>(
                            socket.read().expect("request").to_text().expect("text")
                        )
                        .expect("json"),
                        $command
                    )
                };
            }
            send!(json!({"type":"auth_state","logged_in":false}));
            pairing.recv_timeout(Duration::from_secs(3)).expect("pair");
            send!(json!({"type":"auth_state","logged_in":true}));
            expect_command!(json!({"type":"command","command":"get_state"}));
            send!(json!({"type":"playback_state","status":"playing"}));
            expect_command!(json!({"type":"command","command":"get_queue"}));
            send!(
                json!({"type":"queue_changed","upcoming":[{"item":{"uri":"spotify:track:demo"}}]})
            );
            send!(
                json!({"type":"queue_changed","upcoming":[{"item":{"uri":"spotify:track:replacement"}}]})
            );
            expect_command!(json!({"type":"command","command":"seek","position_ms":2000}));
            send!(json!({"type":"volume_changed","volume":42}));
            send!(json!({"type":"error","message":"synthetic failure"}));
            expect_command!(json!({"type":"command","command":"play","uri":"spotify:track:demo"}));
            send!(json!({"type":"volume_changed","volume":23}));
            send!(json!({"type":"command_result","command":"play"}));
            expect_command!(json!({"type":"command","command":"get_state"}));
            send!(
                json!({"type":"playback_state","status":"playing","item":{"decorations":{"identity":{"name":"Daybreak"}}}})
            );
            expect_command!(json!({"type":"command","command":"get_queue"}));
            send!(json!({"type":"queue_changed","previous":[],"upcoming":[]}));
            send!(json!({"type":"position_sync","position":{"position_ms":1200,"speed":0.0}}));
            send!(json!({"type":"volume_changed","volume":50}));
            send!(json!({"type":"context_changed","context":{"uri":"spotify:album:demo"}}));
            send!(json!({"type":"context_changed","context":null}));
            for level in [55, 60] {
                expect_command!(json!({"type":"command","command":"set_volume","volume":level}));
                send!(json!({"type":"command_result","command":"set_volume"}));
            }
            expect_command!(json!({"type":"command","command":"seek","position_ms":4000}));
            send!(json!({"type":"auth_state","logged_in":false}));
            send!(json!({"type":"error","message":"command requires authentication"}));
            socket.close(None).expect("close");
        });
        block_on(async {
            let mut client = Connection::open(addr).await.expect("connection");
            assert!(matches!(
                client.refresh(None, true).await,
                Err(Error::Rejected)
            ));
            assert!(matches!(
                client.refresh(None, false).await,
                Err(Error::Rejected)
            ));
            pair.send(()).expect("pair");
            assert!(client.next_update().await.expect("auth state").is_none());
            let displayed = client.refresh(None, false).await.expect("login");
            let selection = displayed.queue[0].play().expect("playable");
            client.next_update().await.expect("replacement queue");
            assert!(matches!(
                client.control(Control::Seek(PositionMs::new(2000))).await,
                Err(Error::CommandFailed)
            ));
            assert_eq!(
                client
                    .latest()
                    .and_then(|state| state.volume)
                    .map(Volume::into_inner),
                Some(42)
            );
            let state = client.refresh(Some(selection), false).await.expect("play");
            assert_eq!(
                state.track.title.as_ref().map(|name| name.as_str()),
                Some("Daybreak")
            );
            client.next_update().await.expect("position");
            let state = client.next_update().await.expect("volume").expect("state");
            assert_eq!(
                (
                    state.elapsed_ms().map(PositionMs::into_inner),
                    state.volume.map(Volume::into_inner)
                ),
                (Some(1200), Some(50))
            );
            let album = client.next_update().await.expect("context").expect("state");
            assert!(album.album_context.is_some());
            let cleared = client
                .next_update()
                .await
                .expect("clear context")
                .expect("state");
            assert!(cleared.album_context.is_none());
            assert_eq!(cleared.track, state.track);
            for level in [55, 60] {
                client
                    .control(Control::SetVolume(Volume::try_new(level).expect("volume")))
                    .await
                    .expect("set volume");
            }
            assert!(matches!(
                client.control(Control::Seek(PositionMs::new(4000))).await,
                Err(Error::Rejected)
            ));
            assert!(matches!(client.next_update().await, Err(Error::Rejected)));
            assert!(matches!(client.next_update().await, Err(Error::Offline)));
        });
        server.join().expect("server");
    }
}
