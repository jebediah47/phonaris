use super::*;
mod playback;
use playlist::cache::Cache;
use spotify::{Login, Playlists, Tokens};

const SERVICE: &str = "https://phonaris.local/spotify-library";
const KEYCHAIN: &str = "Unlock your system keychain to use the playlist library.";
const LINK_PREF: &str = "library-linked";
const LINK_PREFIX: &str = "yes:";

fn save_link() -> std::io::Result<Option<Arc<Cache>>> {
    let id = Cache::new_link_id();
    let preference = id
        .as_ref()
        .map_or_else(|| "yes".to_owned(), |id| format!("{LINK_PREFIX}{id}"));
    preferences::write(LINK_PREF, &preference)?;
    Ok(id.as_deref().and_then(Cache::for_link))
}

pub async fn access(
    cached: Option<Tokens>,
    cx: &mut gpui::AsyncApp,
) -> Result<Tokens, &'static str> {
    if let Some(tokens) = cached.filter(|tokens| tokens.expires > std::time::Instant::now()) {
        return Ok(tokens);
    }
    let (client, refresh) = cx
        .update(|cx| cx.read_credentials(SERVICE))
        .await
        .map_err(|_| KEYCHAIN)?
        .ok_or(spotify::EXPIRED)?;
    let mut tokens = spotify::refresh(&client, &refresh).await?;
    if let Some(new) = tokens.refresh.take() {
        cx.update(|cx| cx.write_credentials(SERVICE, &client, new.as_bytes()))
            .await
            .map_err(|_| KEYCHAIN)?;
    }
    Ok(tokens)
}

#[derive(Default)]
pub struct Library {
    pub(crate) now: playback::NowPlaying,
    pub(crate) started: Option<spotify::TrackOrder>,
    pub playlists: Option<Playlists>,
    pub(crate) liked_songs: playlist::PlaylistTracks,
    pub(crate) track_cache: Option<Arc<Cache>>,
    pub linked: bool,
    pub message: Option<&'static str>,
    pub waiting: bool,
    pub busy: Option<gpui::Task<()>>,
    pub client: Option<String>,
    pub(crate) access: Option<Tokens>,
}

fn demo() -> bool {
    std::env::var_os("PHONARIS_DEMO").is_some()
}

impl Library {
    pub fn items<'a>(&'a self, recent: &'a [Track]) -> &'a [Track] {
        self.playlists.as_ref().map_or(recent, |list| &list.items)
    }

    pub fn next_offset(&self) -> Option<usize> {
        self.playlists.as_ref().and_then(|list| {
            (list.more && self.busy.is_none()).then_some(list.offset + spotify::LIMIT)
        })
    }

    fn store(&mut self, mut page: Playlists) {
        if page.offset > 0
            && let Some(list) = &mut self.playlists
        {
            list.items.append(&mut page.items);
            list.offset = page.offset;
            list.more = page.more;
        } else {
            self.playlists = Some(page);
        }
    }

    pub fn new() -> Self {
        let preference = preferences::read(LINK_PREF);
        let linked = demo() || preference == "yes" || preference.starts_with(LINK_PREFIX);
        let track_cache = if demo() {
            Cache::for_link("demo")
        } else if preference == "yes" {
            save_link().ok().flatten()
        } else {
            preference
                .strip_prefix(LINK_PREFIX)
                .and_then(Cache::for_link)
        };
        Self {
            linked,
            track_cache,
            ..Self::default()
        }
    }

    pub fn paste(&mut self, cx: &App) {
        let id = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        let id = id.trim();
        if id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit()) {
            self.client = Some(id.to_owned());
            self.message = Some("Client ID ready. Approve playlist access on this device.");
        } else {
            self.client = None;
            self.message = Some("Copy the 32-character Client ID from your Spotify Web API app.");
        }
    }

    pub fn connect(&mut self, cx: &mut Context<Player>) {
        if self.busy.is_some() {
            return;
        }
        if demo() {
            self.linked = true;
            self.track_cache = Cache::for_link("demo");
            self.fetch(0, None, cx);
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        let login = match Login::new(client) {
            Ok(login) => login,
            Err(e) => {
                self.message = Some(e);
                return;
            }
        };
        let Ok(url) = login.url() else { return };
        self.waiting = true;
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(url));
        self.message =
            Some("Sign-in link copied. Paste it in a browser on this device within three minutes.");
        self.fetch(0, Some(login), cx);
    }

    pub fn cancel(&mut self) {
        if self.waiting {
            self.busy = None;
            self.waiting = false;
            self.message = None;
        }
    }

    pub fn unlink(&mut self, cx: &mut Context<Player>) {
        if self.busy.is_some() {
            return;
        }
        self.linked = false;
        self.now = Default::default();
        self.started = None;
        self.liked_songs = Default::default();
        let track_cache = self.track_cache.clone();
        self.busy = Some(cx.spawn(async move |this, cx| {
            let removed = demo() || cx.update(|cx| cx.delete_credentials(SERVICE)).await.is_ok();
            if removed {
                if !demo() {
                    let _ = preferences::write(LINK_PREF, "");
                }
                if let Some(cache) = track_cache {
                    let _ = cx.background_spawn(async move { cache.clear() }).await;
                }
            }
            let _ = this.update(cx, |p, cx| {
                if removed {
                    p.close_library_playlist();
                    p.library = Self::default();
                } else {
                    p.library.linked = true;
                    p.library.busy = None;
                    p.library.message = Some(KEYCHAIN);
                }
                cx.notify();
            });
        }));
    }

    pub fn fetch(&mut self, offset: usize, login: Option<Login>, cx: &mut Context<Player>) {
        if self.busy.is_some() || (!self.linked && login.is_none()) {
            return;
        }
        if demo() {
            self.busy = Some(cx.spawn(async move |owner, cx| {
                let _ = owner.update(cx, |p, cx| {
                    p.library.busy = None;
                    p.store_playlists(spotify::demo(offset));
                    if offset == 0 {
                        p.prefetch_liked_songs(cx);
                    }
                    cx.notify();
                });
            }));
            return;
        }
        if !self.waiting {
            self.message = Some("Loading playlists…");
        }
        let signing_in = login.is_some();
        let cached = self
            .access
            .clone()
            .filter(|t| t.expires > std::time::Instant::now());
        self.busy = Some(cx.spawn(async move |this, cx| {
            let result = async {
                let mut tokens = if let Some(login) = login {
                    let tokens = login.authorize().await?;
                    this.update(cx, |p, _| p.library.waiting = false)
                        .map_err(|_| KEYCHAIN)?;
                    let refresh = tokens.refresh.as_deref().ok_or(spotify::EXPIRED)?;
                    let track_cache =
                        save_link().map_err(|_| "Could not save your library preference.")?;
                    if cx
                        .update(|cx| {
                            cx.write_credentials(SERVICE, &login.client, refresh.as_bytes())
                        })
                        .await
                        .is_err()
                    {
                        let _ = preferences::write(LINK_PREF, "");
                        return Err(KEYCHAIN);
                    }
                    this.update(cx, |p, _| {
                        p.close_library_playlist();
                        p.library.linked = true;
                        p.library.liked_songs = Default::default();
                        p.library.started = None;
                        p.library.now = Default::default();
                        p.library.track_cache = track_cache;
                    })
                    .map_err(|_| KEYCHAIN)?;
                    tokens
                } else {
                    access(cached, cx).await?
                };
                tokens.refresh = None;
                this.update(cx, |p, cx| {
                    p.library.access = Some(tokens.clone());
                    if offset == 0 {
                        p.library.now = Default::default();
                        p.update_now_playing(cx);
                        p.prefetch_liked_songs(cx);
                    }
                })
                .map_err(|_| KEYCHAIN)?;
                spotify::playlists(&tokens.access, offset).await
            }
            .await;
            if matches!(result, Err(spotify::EXPIRED)) {
                let _ = cx.update(|cx| cx.delete_credentials(SERVICE)).await;
                let _ = preferences::write(LINK_PREF, "");
                if let Ok(Some(cache)) = this.update(cx, |p, cx| {
                    p.close_library_playlist();
                    p.library.linked = false;
                    p.library.liked_songs = Default::default();
                    p.library.started = None;
                    p.library.now = Default::default();
                    cx.notify();
                    p.library.track_cache.take()
                }) {
                    let _ = cx.background_spawn(async move { cache.clear() }).await;
                }
            }
            let _ = this.update(cx, |p, cx| {
                p.library.waiting = false;
                p.library.busy = None;
                match result {
                    Ok(page) => {
                        p.store_playlists(page);
                        if signing_in && p.page == Page::Library {
                            p.navigate(Page::Home);
                        }
                    }
                    Err(e) => {
                        if e == spotify::EXPIRED {
                            p.library = Self::default();
                        }
                        p.library.message = Some(e);
                    }
                }
                cx.notify();
            });
        }));
    }
}

impl Player {
    fn store_playlists(&mut self, page: Playlists) {
        let choices = self.choices.get_mut();
        if self.page == Page::Home
            && let Some(liked_songs) = choices
                .iter()
                .position(|(choice, _)| matches!(choice, Choice::OpenLikedSongs))
        {
            let shelf_len = choices[liked_songs + 1..]
                .iter()
                .take_while(|(choice, _)| matches!(choice, Choice::OpenPlaylist(..)))
                .count();
            if self.cursor > liked_songs + shelf_len {
                self.cursor += page.items.len();
                if page.offset == 0 {
                    self.cursor -= shelf_len;
                }
            }
        }
        self.library.store(page);
        self.library.message = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_more_keeps_the_existing_playlist_shelf_in_order() {
        let mut library = Library::default();
        library.store(spotify::demo(0));
        assert_eq!(library.next_offset(), Some(spotify::LIMIT));

        library.store(spotify::demo(spotify::LIMIT));
        let titles: Vec<_> = library
            .items(&[])
            .iter()
            .filter_map(|track| track.title.as_ref().map(|title| title.as_str()))
            .collect();
        assert_eq!(
            titles,
            [
                "Night Drive",
                "Daylight",
                "On Repeat",
                "Piano",
                "Quiet Hours",
                "After Dark",
                "Sunday"
            ]
        );
        assert_eq!(library.next_offset(), None);
    }
}
