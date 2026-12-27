//! Optional Spotify Web API access. Soloist remains the only playback controller.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;
use sha2::{Digest, Sha256};
use smol::{
    Timer, future,
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    process::Command,
};
use soloist::{CoverUrl, SpotifyUri, Track, TrackTitle};
use std::{
    process::Stdio,
    time::{Duration, Instant},
};
use url::Url;

type Result<T> = std::result::Result<T, &'static str>;
const NETWORK: &str = "Could not reach Spotify. Check your connection and retry.";
const INVALID: &str = "Spotify returned an unexpected response.";
pub const EXPIRED: &str = "Playlist access expired. Link your library again.";
pub const LIMIT: usize = 5;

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
            ("scope", "playlist-read-private playlist-read-collaborative"),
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
            "@-",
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
        "400" if json.contains("invalid_grant") => Err(EXPIRED),
        "400" | "401" => Err("Check your Spotify Client ID and registered redirect URI."),
        "403" => Err("Check playlist access and your Spotify app’s allowed users."),
        "429" => Err("Spotify is rate limiting requests. Try again later."),
        _ => Err(NETWORK),
    }
}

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
