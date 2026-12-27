//! Spotify Web API access for the playlist library and starting a playlist at a track.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;
use sha2::{Digest, Sha256};
use smol::{
    Timer, future,
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    process::Command,
};
use soloist::{AlbumName, ArtistName, CoverUrl, SpotifyUri, Track, TrackTitle};
use std::{
    process::Stdio,
    time::{Duration, Instant},
};
use url::Url;

type Result<T> = std::result::Result<T, &'static str>;
const NETWORK: &str = "Could not reach Spotify. Check your connection and retry.";
const INVALID: &str = "Spotify returned an unexpected response.";
const NOT_FOUND: &str = "Spotify could not find this item.";
const FORBIDDEN: &str = "Check playlist access and your Spotify app’s allowed users.";
pub const EXPIRED: &str = "Playlist access expired. Link your library again.";
pub const PLAYLIST_CHANGED: &str = "The playlist changed in Spotify. Refreshing tracks…";
pub const LIMIT: usize = 5;
const TRACK_LIMIT: usize = 50;
const QUEUE_LIMIT: usize = 50;

pub struct Login {
    listener: TcpListener,
    redirect: String,
    state: String,
    verifier: String,
    pub client: String,
}

fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Could not start secure sign-in.")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

impl Login {
    pub fn new(client: String) -> Result<Self> {
        if client.len() != 32 || !client.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err("Copy the 32-character Web API Client ID and try again.");
        }
        let failed = "Could not start the local Spotify callback.";
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|_| failed)?;
        let redirect = format!(
            "http://{}/callback",
            listener.local_addr().map_err(|_| failed)?
        );
        Ok(Self {
            listener: listener.try_into().map_err(|_| failed)?,
            redirect,
            client,
            state: random()?,
            verifier: random()?,
        })
    }

    pub fn url(&self) -> Result<String> {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(self.verifier.as_bytes()));
        let mut url = Url::parse("https://accounts.spotify.com/authorize").map_err(|_| INVALID)?;
        url.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("client_id", &self.client),
            ("redirect_uri", &self.redirect),
            ("scope", "playlist-read-private playlist-read-collaborative user-library-read user-read-playback-state user-modify-playback-state"),
            ("state", &self.state),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
        ]);
        Ok(url.into())
    }

    fn callback(&self, line: &str) -> Option<Result<String>> {
        let target = line.strip_prefix("GET /callback?")?.split_once(' ')?.0;
        let mut params = url::form_urlencoded::parse(target.as_bytes());
        let (_, state) = params.clone().find(|(k, _)| k == "state")?;
        if state != self.state {
            return None;
        }
        Some(
            params
                .find(|(k, v)| k == "code" && !v.is_empty())
                .map(|(_, code)| code.into_owned())
                .ok_or("Spotify sign-in was declined."),
        )
    }

    async fn wait(&self) -> Result<String> {
        loop {
            let (mut stream, _) = self.listener.accept().await.map_err(|_| NETWORK)?;
            let mut line = String::new();
            let read = async {
                BufReader::new((&mut stream).take(8192))
                    .read_line(&mut line)
                    .await
                    .ok()?;
                self.callback(&line)
            };
            let result = future::or(read, async {
                Timer::after(Duration::from_secs(3)).await;
                None
            })
            .await;
            let response = if result.is_some() {
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nConnection: close\r\n\r\nReturn to Phonaris to check your playlist connection."
            } else {
                "HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\nInvalid callback."
            };
            let _ = stream.write_all(response.as_bytes()).await;
            if let Some(code) = result {
                return code;
            }
        }
    }

    pub async fn authorize(&self) -> Result<Tokens> {
        let code = future::or(self.wait(), async {
            Timer::after(Duration::from_secs(180)).await;
            Err("Sign-in timed out. Start again.")
        })
        .await?;
        tokens(&[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("client_id", &self.client),
            ("redirect_uri", &self.redirect),
            ("code_verifier", &self.verifier),
        ])
        .await
    }
}

// Keep bearer headers, authorization codes and refresh tokens out of process arguments.
async fn request(endpoint: &str, option: &str, input: &str) -> Result<Value> {
    let mut child = Command::new("curl")
        .args([
            "-q",
            "--silent",
            "--max-time",
            "15",
            "--max-filesize",
            "2097152",
            "--write-out",
            "\n%{http_code}",
            option,
            if option == "--config" { "-" } else { "@-" },
            endpoint,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| NETWORK)?;
    let mut stdin = child.stdin.take().ok_or(NETWORK)?;
    stdin
        .write_all(input.as_bytes())
        .await
        .map_err(|_| NETWORK)?;
    drop(stdin);
    let output = child.output().await.map_err(|_| NETWORK)?;
    if !output.status.success() {
        return Err(NETWORK);
    }
    let text = std::str::from_utf8(&output.stdout).map_err(|_| INVALID)?;
    let (json, status) = text.rsplit_once('\n').ok_or(INVALID)?;
    match status {
        "200" => serde_json::from_str(json).map_err(|_| INVALID),
        "204" => Ok(Value::Null),
        "400" if json.contains("invalid_grant") => Err(EXPIRED),
        "400" | "401" => Err("Check your Spotify Client ID and registered redirect URI."),
        "403" => Err(FORBIDDEN),
        "404" => Err(NOT_FOUND),
        "429" => Err("Spotify is rate limiting requests. Try again later."),
        _ => Err(NETWORK),
    }
}

#[derive(Clone)]
pub struct Tokens {
    pub access: String,
    pub refresh: Option<String>,
    pub expires: Instant,
}

async fn tokens(params: &[(&str, &str)]) -> Result<Tokens> {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(params.iter().copied())
        .finish();
    let data = request(
        "https://accounts.spotify.com/api/token",
        "--data-binary",
        &body,
    )
    .await?;
    let access = data["access_token"]
        .as_str()
        .filter(|s| !s.is_empty() && !s.contains(char::is_control))
        .ok_or(INVALID)?;
    let seconds = data["expires_in"].as_u64().unwrap_or(3600).min(3600);
    Ok(Tokens {
        access: access.to_owned(),
        refresh: data["refresh_token"]
            .as_str()
            .filter(|v| !v.is_empty())
            .map(str::to_owned),
        expires: Instant::now() + Duration::from_secs(seconds.saturating_sub(60)),
    })
}

pub async fn refresh(client: &str, token: &[u8]) -> Result<Tokens> {
    tokens(&[
        ("grant_type", "refresh_token"),
        ("client_id", client),
        (
            "refresh_token",
            std::str::from_utf8(token).map_err(|_| EXPIRED)?,
        ),
    ])
    .await
}

pub struct Playlists {
    pub items: Vec<Track>,
    pub offset: usize,
    pub more: bool,
}

fn playlist(data: &Value) -> Option<Track> {
    let uri = SpotifyUri::try_new(data["uri"].as_str()?).ok()?;
    let title = TrackTitle::try_new(data["name"].as_str()?).ok()?;
    let cover = data["images"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, image)| {
            let url = CoverUrl::try_new(image["url"].as_str()?).ok()?;
            Some((
                image["width"].as_u64().unwrap_or(0),
                std::cmp::Reverse(index),
                url,
            ))
        })
        .max_by_key(|(width, index, _)| (*width, *index))
        .map(|(_, _, url)| url);
    Track::playlist(uri, title, cover)
}

fn page(data: &Value, offset: usize) -> Result<Playlists> {
    let items = data["items"].as_array().ok_or(INVALID)?;
    Ok(Playlists {
        items: items.iter().take(LIMIT).filter_map(playlist).collect(),
        offset,
        more: data["next"].is_string() && !items.is_empty() && offset < 100_000,
    })
}

pub async fn playlists(access: &str, offset: usize) -> Result<Playlists> {
    let endpoint = format!("https://api.spotify.com/v1/me/playlists?limit={LIMIT}&offset={offset}");
    let data = request(
        &endpoint,
        "--header",
        &format!("Authorization: Bearer {access}"),
    )
    .await?;
    page(&data, offset)
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct PlaylistItem {
    pub position: usize,
    pub duration_ms: Option<soloist::DurationMs>,
    pub uri: Option<SpotifyUri>,
    pub title: Option<TrackTitle>,
    pub artist: Option<ArtistName>,
    pub album: Option<AlbumName>,
    pub cover: Option<CoverUrl>,
}

fn playlist_item(row: &Value, position: usize) -> PlaylistItem {
    let data = row
        .get("item")
        .or_else(|| row.get("track"))
        .unwrap_or(&Value::Null);
    let artist = data["artists"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|artist| ArtistName::try_new(artist["name"].as_str()?).ok())
        .map(ArtistName::into_inner)
        .collect::<Vec<_>>()
        .join(", ");
    let cover = data["album"]["images"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|image| {
            let url = CoverUrl::try_new(image["url"].as_str()?).ok()?;
            Some((image["width"].as_u64().unwrap_or(u64::MAX), url))
        })
        .min_by_key(|(width, _)| *width)
        .map(|(_, url)| url);
    PlaylistItem {
        position,
        duration_ms: data["duration_ms"]
            .as_u64()
            .and_then(|ms| soloist::DurationMs::try_new(ms).ok()),
        uri: data["uri"]
            .as_str()
            .and_then(|uri| SpotifyUri::try_new(uri).ok())
            .filter(|uri| {
                (uri.starts_with("spotify:track:") || uri.starts_with("spotify:episode:"))
                    && data["is_playable"].as_bool() != Some(false)
            }),
        title: data["name"]
            .as_str()
            .and_then(|title| TrackTitle::try_new(title).ok()),
        artist: ArtistName::try_new(artist).ok(),
        album: data["album"]["name"]
            .as_str()
            .and_then(|album| AlbumName::try_new(album).ok()),
        cover,
    }
}

fn playlist_items_page(data: &Value, offset: usize) -> Result<(Vec<PlaylistItem>, Option<usize>)> {
    let rows = data["items"].as_array().ok_or(INVALID)?;
    let next = (!rows.is_empty() && data["next"].is_string()).then_some(offset + rows.len());
    Ok((
        rows.iter()
            .enumerate()
            .map(|(index, row)| playlist_item(row, offset + index))
            .collect(),
        next,
    ))
}

pub async fn playlist_items(
    access: &str,
    playlist: &SpotifyUri,
    offset: usize,
) -> Result<(Vec<PlaylistItem>, Option<usize>, Option<usize>)> {
    let data = request_playlist_items(access, playlist, offset, TRACK_LIMIT, "").await?;
    let (items, next) = playlist_items_page(&data, offset)?;
    Ok((items, next, page_total(&data)))
}

pub async fn is_saved(access: &str, track: &SpotifyUri) -> Result<bool> {
    let mut url =
        Url::parse("https://api.spotify.com/v1/me/library/contains").map_err(|_| INVALID)?;
    url.query_pairs_mut().append_pair("uris", track);
    let response = request(
        url.as_str(),
        "--header",
        &format!("Authorization: Bearer {access}"),
    )
    .await?;
    response[0].as_bool().ok_or(INVALID)
}

pub async fn liked_items(
    access: &str,
    offset: usize,
) -> Result<(Vec<PlaylistItem>, Option<usize>, Option<usize>)> {
    let endpoint =
        format!("https://api.spotify.com/v1/me/tracks?limit={TRACK_LIMIT}&offset={offset}");
    let data = request(
        &endpoint,
        "--header",
        &format!("Authorization: Bearer {access}"),
    )
    .await
    .map_err(|error| {
        if error == FORBIDDEN {
            "Relink your Spotify library to grant access to Liked Songs."
        } else {
            error
        }
    })?;
    let (items, next) = playlist_items_page(&data, offset)?;
    Ok((items, next, page_total(&data)))
}

async fn request_playlist_items(
    access: &str,
    playlist: &SpotifyUri,
    offset: usize,
    limit: usize,
    fields: &str,
) -> Result<Value> {
    let id = playlist
        .strip_prefix("spotify:playlist:")
        .filter(|id| id.bytes().all(|c| c.is_ascii_alphanumeric()))
        .ok_or(INVALID)?;
    let endpoint = format!(
        "https://api.spotify.com/v1/playlists/{id}/items?limit={limit}&offset={offset}{fields}"
    );
    request(
        &endpoint,
        "--header",
        &format!("Authorization: Bearer {access}"),
    )
    .await
    .map_err(|error| {
        if error == NOT_FOUND {
            "Spotify doesn’t share tracks for this playlist."
        } else {
            error
        }
    })
}

#[derive(Default)]
pub(crate) struct TrackOrder {
    pub source: Option<SpotifyUri>,
    pub uris: Vec<Option<SpotifyUri>>,
    pub total: Option<usize>,
    pub selected: Option<usize>,
}

impl TrackOrder {
    pub fn complete(&self) -> bool {
        self.total.is_some_and(|total| self.uris.len() >= total)
    }

    pub fn contains(&self, track: Option<&SpotifyUri>) -> bool {
        track.is_some() && self.uris.iter().any(|uri| uri.as_ref() == track)
    }

    pub fn starts_with_track(&self, track: Option<&SpotifyUri>) -> bool {
        match self.selected {
            Some(index) => {
                track.is_some() && self.uris.get(index).and_then(Option::as_ref) == track
            }
            None => self.contains(track),
        }
    }

    pub fn follow(
        &mut self,
        previous: Option<usize>,
        track: Option<&SpotifyUri>,
        skip: Option<isize>,
    ) {
        self.selected = previous.and_then(|index| {
            let neighbor = |step| {
                index.checked_add_signed(step).filter(|&i| {
                    track.is_some() && self.uris.get(i).and_then(Option::as_ref) == track
                })
            };
            match skip {
                Some(step) => neighbor(step),
                // External changes don't tell us which way playback moved.
                None => neighbor(-1).xor(neighbor(1)),
            }
        });
    }

    pub fn position(&self, track: Option<&SpotifyUri>) -> Option<(usize, usize)> {
        let track = track?;
        let index = self
            .selected
            .filter(|&index| self.uris.get(index).and_then(Option::as_ref) == Some(track))
            .or_else(|| {
                let mut matches = self
                    .uris
                    .iter()
                    .enumerate()
                    .filter(|(_, uri)| uri.as_ref() == Some(track));
                let (index, _) = matches.next()?;
                matches.next().is_none().then_some(index)
            })?;
        let total = self.total?;
        (index < total).then_some((index, total))
    }
}

pub async fn source_page(
    access: &str,
    source: &SpotifyUri,
    offset: usize,
) -> Result<(Vec<Option<SpotifyUri>>, usize)> {
    let album = source.strip_prefix("spotify:album:");
    let data = if let Some(id) = album {
        if !id.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err(INVALID);
        }
        request(
            &format!(
                "https://api.spotify.com/v1/albums/{id}/tracks?limit={TRACK_LIMIT}&offset={offset}"
            ),
            "--header",
            &format!("Authorization: Bearer {access}"),
        )
        .await?
    } else {
        request_playlist_items(
            access,
            source,
            offset,
            100,
            "&fields=total,items(item(uri),track(uri))",
        )
        .await?
    };
    source_items(&data, album.is_some(), offset)
}

fn page_total(data: &Value) -> Option<usize> {
    usize::try_from(data["total"].as_u64()?).ok()
}

fn source_items(
    data: &Value,
    album: bool,
    offset: usize,
) -> Result<(Vec<Option<SpotifyUri>>, usize)> {
    let total = page_total(data).ok_or(INVALID)?;
    let rows = data["items"].as_array().ok_or(INVALID)?;
    if rows.is_empty() || offset + rows.len() > total {
        return Err(INVALID);
    }
    let uris = rows
        .iter()
        .map(|row| {
            let track = if album {
                row
            } else {
                row.get("item").or_else(|| row.get("track"))?
            };
            SpotifyUri::try_new(track["uri"].as_str()?).ok()
        })
        .collect();
    Ok((uris, total))
}

fn active_device_id<'a>(data: &'a Value, name: &str) -> Option<&'a str> {
    let mut matching = data["devices"]
        .as_array()?
        .iter()
        .filter(|device| device["name"].as_str() == Some(name));
    let device = matching.next()?;
    if matching.next().is_some()
        || device["is_active"].as_bool() != Some(true)
        || device["is_restricted"].as_bool() != Some(false)
    {
        return None;
    }
    device["id"].as_str().filter(|id| !id.is_empty())
}

pub async fn start_playlist_item(
    access: &str,
    device: &str,
    playlist: &SpotifyUri,
    position: usize,
    item: &SpotifyUri,
    receiver_still_active: impl FnOnce() -> bool,
) -> Result<Option<usize>> {
    let row = request_playlist_items(access, playlist, position, 1, "").await?;
    if row["items"]
        .as_array()
        .and_then(|items| items.first())
        .and_then(|row| playlist_item(row, position).uri)
        .as_ref()
        != Some(item)
    {
        return Err(PLAYLIST_CHANGED);
    }
    let body = playlist_playback_body(playlist, position);
    start_on_receiver(access, device, &body, receiver_still_active).await?;
    Ok(page_total(&row))
}

pub async fn start_queue(
    access: &str,
    device: &str,
    tracks: &[SpotifyUri],
    receiver_still_active: impl FnOnce() -> bool,
) -> Result<()> {
    let body = queue_body(tracks);
    start_on_receiver(access, device, &body, receiver_still_active).await
}

pub fn liked_playback_queue(items: &[PlaylistItem]) -> Vec<SpotifyUri> {
    // shortcut: queue up to 50 loaded tracks until Spotify exposes a saved-tracks playback context.
    items
        .iter()
        .filter_map(|item| item.uri.clone())
        .take(QUEUE_LIMIT)
        .collect()
}

pub fn shuffled_queue(items: &[PlaylistItem]) -> Vec<SpotifyUri> {
    let playable = items.iter().filter_map(|item| item.uri.as_ref());
    let mut sample = fastrand::choose_multiple(playable, QUEUE_LIMIT);
    fastrand::shuffle(&mut sample);
    sample.into_iter().cloned().collect()
}

fn queue_body(tracks: &[SpotifyUri]) -> Value {
    serde_json::json!({"uris": tracks})
}

async fn start_on_receiver(
    access: &str,
    device: &str,
    body: &Value,
    receiver_still_active: impl FnOnce() -> bool,
) -> Result<()> {
    let header = format!("Authorization: Bearer {access}");
    let devices = request(
        "https://api.spotify.com/v1/me/player/devices",
        "--header",
        &header,
    )
    .await
    .map_err(
        |_| "Could not check the active receiver. Relink your library to grant playback access.",
    )?;
    let id = active_device_id(&devices, device).ok_or(
        "Select this receiver in Spotify Connect. Give it a unique device name if needed.",
    )?;
    if !receiver_still_active() {
        return Err("The receiver or linked library changed. Select the track again.");
    }
    let mut endpoint =
        Url::parse("https://api.spotify.com/v1/me/player/play").map_err(|_| INVALID)?;
    endpoint.query_pairs_mut().append_pair("device_id", id);
    put_playback(endpoint.as_str(), &header, body)
        .await
        .map_err(|_| "Could not start playback. Check playback access or relink your library.")
}

fn playlist_playback_body(playlist: &SpotifyUri, position: usize) -> Value {
    serde_json::json!({"context_uri":playlist.as_str(),"offset":{"position":position}})
}

async fn put_playback(endpoint: &str, header: &str, body: &Value) -> Result<()> {
    let config = format!(
        "request = PUT\nheader = {}\njson = {}\n",
        serde_json::json!(header),
        serde_json::json!(body.to_string())
    );
    request(endpoint, "--config", &config).await?;
    Ok(())
}

pub fn demo_items(offset: usize) -> (Vec<PlaylistItem>, Option<usize>) {
    let items = [
        ("Orbit", "North Quay Trio", "Soundings", "demoThumbnail"),
        ("Daybreak", "North Quay Trio", "First Light", "demoDaybreak"),
        (
            "Long Way Home Through the City After Midnight",
            "The Night Shift",
            "After Hours",
            "demo6",
        ),
        ("Harbor Lights", "Mira Vale", "Tidal Lines", "demo3"),
        ("Quiet Signal", "Mira Vale", "Tidal Lines", "demo4"),
    ];
    let tracks = items.iter().enumerate().skip(offset).take(2).map(|(position, (title, artist, album, cover))| {
        let uri = match position { 0 => "Orbit", 1 => "Daybreak", 2 => "LongWayHome", 3 => "HarborLights", _ => "QuietSignal" };
        playlist_item(&serde_json::json!({"item": {
            "uri":format!("spotify:track:{uri}"), "name":title,"duration_ms":360000,"artists":[{"name":artist}],
            "album":{"name":album,"images":[{"url":format!("https://i.scdn.co/image/{cover}")}]}
        }}), position)
    }).collect();
    (tracks, (offset + 2 < items.len()).then_some(offset + 2))
}

pub fn demo(offset: usize) -> Playlists {
    let items = [
        "Night Drive",
        "Daylight",
        "On Repeat",
        "Piano",
        "Quiet Hours",
        "After Dark",
        "Sunday",
    ]
    .iter()
    .enumerate()
    .skip(offset)
    .take(LIMIT)
    .filter_map(|(i, name)| {
        playlist(&serde_json::json!({
            "uri":format!("spotify:playlist:demo{i}"),
            "name":name,
            "images":[{"url":format!("https://i.scdn.co/image/demo{i}")}]
        }))
    })
    .collect();
    Playlists {
        items,
        offset,
        more: offset == 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_position_keeps_missing_rows_and_counts_beyond_the_loaded_page() {
        let track = SpotifyUri::try_new("spotify:track:demo").expect("track");
        for (album, row) in [
            (true, serde_json::json!({"uri":track})),
            (false, serde_json::json!({"item":{"uri":track}})),
        ] {
            let data = serde_json::json!({"total":128, "items":[null, row]});
            let (page, total) = source_items(&data, album, 14).expect("page");
            let mut order = TrackOrder {
                uris: vec![None; 14],
                total: Some(total),
                ..Default::default()
            };
            order.uris.extend(page);
            assert_eq!(order.position(Some(&track)), Some((15, 128)));
            assert!(!order.complete());
            order.uris.push(Some(track.clone()));
            order.selected = Some(16);
            assert_eq!(order.position(Some(&track)), Some((16, 128)));
            assert_eq!(order.position(None), None);
        }
    }

    #[test]
    fn late_page_keeps_the_absolute_index() {
        let track = SpotifyUri::try_new("spotify:track:last").expect("track");
        let data = serde_json::json!({"total":10000, "items":[{"item":{"uri":track}}]});
        let (page, total) = source_items(&data, false, 9999).expect("last page");
        let mut order = TrackOrder {
            uris: vec![None; 9999],
            total: Some(total),
            ..Default::default()
        };
        order.uris.extend(page);
        assert_eq!(order.position(Some(&track)), Some((9999, 10000)));
    }

    #[test]
    fn repeated_tracks_follow_the_previous_song_or_stay_unknown() {
        let a = SpotifyUri::try_new("spotify:track:A").expect("track");
        let b = SpotifyUri::try_new("spotify:track:B").expect("track");
        let mut order = TrackOrder {
            uris: vec![Some(a.clone()), Some(b.clone()), Some(a.clone())],
            selected: Some(0),
            ..Default::default()
        };
        assert!(order.contains(Some(&a)));
        assert_eq!(order.position(Some(&a)), None);
        order.total = Some(3);
        assert_eq!(order.position(Some(&a)), Some((0, 3)));
        assert!(!order.starts_with_track(Some(&b)));
        assert!(order.starts_with_track(Some(&a)));
        order.follow(Some(0), Some(&b), None);
        assert_eq!(order.position(Some(&b)), Some((1, 3)));
        order.follow(Some(1), Some(&a), Some(1));
        assert_eq!(order.position(Some(&a)), Some((2, 3)));
        order.follow(Some(1), Some(&a), Some(-1));
        assert_eq!(order.position(Some(&a)), Some((0, 3)));
        order.follow(Some(1), Some(&a), None);
        assert_eq!(order.position(Some(&a)), None);
    }

    #[test]
    fn playlist_items_keep_missing_entries_and_original_positions() {
        let response = serde_json::json!({"next":"next","items":[
            {"item":null},
            {"track":{"uri":"spotify:track:demo","name":"Orbit","artists":[{"name":"North Quay"},{"name":"Mira Vale"}],
                "album":{"name":"Soundings","images":[
                    {"width":640,"url":"https://i.scdn.co/image/full"},
                    {"width":64,"url":"https://i.scdn.co/image/thumb"}
                ]}}}
        ]});
        let (items, next) = playlist_items_page(&response, 50).expect("playlist page");
        assert!(items[0].uri.is_none());
        assert_eq!(items[1].position, 51);
        assert_eq!(
            items[1].artist.as_ref().expect("artists").as_str(),
            "North Quay, Mira Vale"
        );
        assert_eq!(
            items[1].cover.as_ref().expect("thumbnail").as_str(),
            "https://i.scdn.co/image/thumb"
        );
        assert_eq!(next, Some(52));
    }

    #[test]
    fn saved_tracks_keep_spotify_order_across_batches() {
        let first = serde_json::json!({"next":"next","items":[
            {"track":{"uri":"spotify:track:newest","name":"Newest"}},
            {"track":{"uri":"spotify:track:next","name":"Next"}}
        ]});
        let last = serde_json::json!({"next":null,"items":[
            {"track":{"uri":"spotify:track:older","name":"Older"}}
        ]});
        let (mut items, next) = playlist_items_page(&first, 0).expect("first saved tracks");
        let (more, next) =
            playlist_items_page(&last, next.expect("next offset")).expect("last saved tracks");
        items.extend(more);
        assert_eq!(
            items.iter().map(|row| row.position).collect::<Vec<_>>(),
            [0, 1, 2]
        );
        assert_eq!(next, None);
        assert_eq!(
            items[2].uri.as_ref().expect("older track").as_str(),
            "spotify:track:older"
        );
    }

    #[test]
    fn starting_a_playlist_track_requires_one_matching_active_receiver() {
        let device = serde_json::json!({"id":"receiver","name":"Phonaris","is_active":true,"is_restricted":false});
        let mut response = serde_json::json!({"devices":[device.clone()]});
        assert_eq!(active_device_id(&response, "Phonaris"), Some("receiver"));
        assert!(active_device_id(&response, "Other receiver").is_none());
        response["devices"] = serde_json::json!([device.clone(), device]);
        assert!(active_device_id(&response, "Phonaris").is_none());
    }

    #[test]
    fn sends_playlist_context_and_original_offset_in_a_put() {
        let playlist = SpotifyUri::try_new("spotify:playlist:demo").expect("playlist URI");
        assert_playback_put(
            playlist_playback_body(&playlist, 52),
            serde_json::json!({"context_uri":"spotify:playlist:demo","offset":{"position":52}}),
        );
    }

    #[test]
    fn sends_a_bounded_liked_songs_queue_in_saved_order() {
        let saved: Vec<_> = (0..60)
            .map(|index| {
                playlist_item(
                    &serde_json::json!({"track": {"uri":format!("spotify:track:saved{index}")}}),
                    index,
                )
            })
            .collect();
        let tracks = liked_playback_queue(&saved[3..]);
        let expected = (3..53)
            .map(|index| format!("spotify:track:saved{index}"))
            .collect::<Vec<_>>();
        assert_playback_put(queue_body(&tracks), serde_json::json!({"uris":expected}));
    }

    #[test]
    fn shuffle_samples_playable_tracks_without_replacement() {
        let saved: Vec<_> = (0..70).map(|i| playlist_item(
            &serde_json::json!({"item":{"uri":format!("spotify:track:song{i}"),"is_playable":i > 0}}), i
        )).collect();
        let queue = shuffled_queue(&saved);
        assert_eq!(queue.len(), QUEUE_LIMIT);
        let unique: std::collections::HashSet<_> = queue.iter().map(|uri| uri.as_str()).collect();
        assert_eq!(unique.len(), QUEUE_LIMIT);
        assert!(!unique.contains("spotify:track:song0"));
        assert!(shuffled_queue(&saved[..1]).is_empty());
    }

    fn assert_playback_put(body: Value, expected: Value) {
        smol::block_on(async {
            let server = TcpListener::bind(("127.0.0.1", 0))
                .await
                .expect("test listener");
            let endpoint = format!(
                "http://{}/me/player/play?device_id=receiver",
                server.local_addr().expect("address")
            );
            let serve = async {
                let (stream, _) = server.accept().await.expect("request");
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                reader.read_line(&mut line).await.expect("request line");
                assert!(line.starts_with("PUT /me/player/play?device_id=receiver "));
                let mut length = 0;
                let mut authorized = false;
                loop {
                    line.clear();
                    if reader.read_line(&mut line).await.expect("header") == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.strip_prefix("Content-Length:") {
                        length = value.trim().parse().expect("length");
                    }
                    authorized |= line.trim() == "Authorization: Bearer synthetic";
                }
                assert!(authorized);
                let mut body = vec![0; length];
                reader.read_exact(&mut body).await.expect("body");
                let body: Value = serde_json::from_slice(&body).expect("playback JSON");
                assert_eq!(body, expected);
                reader
                    .get_mut()
                    .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                    .await
                    .expect("reply");
            };
            let exchange = future::zip(
                serve,
                put_playback(&endpoint, "Authorization: Bearer synthetic", &body),
            );
            let (_, result) = future::or(exchange, async {
                Timer::after(Duration::from_secs(5)).await;
                ((), Err("local server timeout"))
            })
            .await;
            assert_eq!(result, Ok(()));
        });
    }
    #[test]
    fn playlist_pages_skip_invalid_uris_and_accept_missing_covers() {
        let data = serde_json::json!({"items":[
            {"name":"My music","uri":"spotify:playlist:abc","images":null},
            {"name":"Bad","uri":"spotify:track:demo"},
            {"name":"Mosaic","uri":"spotify:playlist:demo","images":[
                {"url":"http://127.0.0.1/private"},{"url":"https://mosaic.scdn.co/640/abc"}]}
        ],"next":"ignored"});
        let page = page(&data, 5).expect("page");
        assert_eq!(page.items.len(), 2);
        assert!(page.items[0].cover.is_none());
        assert!(page.items[1].cover.is_some());
        assert!(page.more);
        assert_eq!(page.offset, 5);
    }

    #[test]
    fn callback_listener_and_http_transport_work_on_loopback() {
        smol::block_on(async {
            let login = Login::new("a".repeat(32)).expect("login");
            let browser = async {
                let mut stream =
                    smol::net::TcpStream::connect(login.listener.local_addr().expect("address"))
                        .await
                        .expect("connect");
                stream
                    .write_all(
                        format!(
                            "GET /callback?code=demo&state={} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
                            login.state
                        )
                        .as_bytes(),
                    )
                    .await
                    .expect("send");
                let mut reply = String::new();
                stream.read_to_string(&mut reply).await.expect("reply");
                assert!(reply.starts_with("HTTP/1.1 200"));
            };
            let (code, ()) = future::zip(login.wait(), browser).await;
            assert_eq!(code, Ok(String::from("demo")));

            let server = TcpListener::bind(("127.0.0.1", 0))
                .await
                .expect("test listener");
            let endpoint = format!(
                "http://{}/me/playlists",
                server.local_addr().expect("address")
            );
            let serve = async {
                let (stream, _) = server.accept().await.expect("request");
                let mut reader = BufReader::new(stream);
                let mut header = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.expect("read") == 0 || line == "\r\n" {
                        break;
                    }
                    header.push_str(&line);
                }
                assert!(header.contains("Authorization: Bearer synthetic"));
                reader.get_mut().write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{\"items\":[]}").await.expect("write");
            };
            let exchange = future::zip(
                serve,
                request(&endpoint, "--header", "Authorization: Bearer synthetic"),
            );
            let (_, result) = future::or(exchange, async {
                Timer::after(Duration::from_secs(5)).await;
                ((), Err("local server timeout"))
            })
            .await;
            assert!(result.expect("transport")["items"].is_array());
        });
    }

    #[test]
    fn login_checks_callback_state_and_exchanges_only_the_code() {
        let login = Login::new("a".repeat(32)).expect("local login");
        let url = login.url().expect("url");
        assert!(url.contains("code_challenge_method=S256"));
        assert!(!url.contains(&login.verifier));
        assert!(
            login
                .callback("GET /callback?state=bad&code=x HTTP/1.1")
                .is_none()
        );
        let path = format!("GET /callback?state={}&code=abc%2B1 HTTP/1.1", login.state);
        assert_eq!(login.callback(&path), Some(Ok("abc+1".into())));
    }
}
