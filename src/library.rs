use super::*;
use spotify::{Login, Playlists, Tokens};

const SERVICE: &str = "https://phonaris.local/spotify-library";
const KEYCHAIN: &str = "Unlock your system keychain to use the playlist library.";

#[derive(Default)]
pub struct Library {
    pub page: Option<Playlists>,
    pub linked: bool,
    pub message: Option<&'static str>,
    pub waiting: bool,
    pub busy: Option<gpui::Task<()>>,
    pub client: Option<String>,
    access: Option<Tokens>,
}

fn demo() -> bool {
    std::env::var_os("PHONARIS_DEMO").is_some()
}

impl Library {
    pub fn items<'a>(&'a self, recent: &'a [Track]) -> &'a [Track] {
        self.page.as_ref().map_or(recent, |page| &page.items)
    }

    pub fn new() -> Self {
        Self {
            linked: demo() || preferences::read("library-linked") == "yes",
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

    pub fn connect(&mut self, tv: bool, cx: &mut Context<Player>) {
        if self.busy.is_some() {
            return;
        }
        if demo() {
            self.linked = true;
            self.page = Some(spotify::demo(0));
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
        if tv {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(url));
            self.message = Some(
                "Sign-in link copied. Paste it in a browser on this device within three minutes.",
            );
        } else {
            cx.open_url(&url);
            self.message = Some("Approve read-only playlist access in your browser.");
        }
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
        self.busy = Some(cx.spawn(async move |this, cx| {
            let removed = demo() || cx.update(|cx| cx.delete_credentials(SERVICE)).await.is_ok();
            let _ = this.update(cx, |p, cx| {
                if removed {
                    if !demo() {
                        let _ = preferences::write("library-linked", "");
                    }
                    p.library = Self::default();
                } else {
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
            self.page = Some(spotify::demo(offset));
            return;
        }
        if !self.waiting {
            self.message = Some("Loading playlists…");
        }
        let signing_in = login.is_some();
        let cached = self
            .access
            .take()
            .filter(|t| t.expires > std::time::Instant::now());
        self.busy = Some(cx.spawn(async move |this, cx| {
            let result = async {
                let mut tokens = if let Some(login) = login {
                    let tokens = login.authorize().await?;
                    this.update(cx, |p, _| p.library.waiting = false)
                        .map_err(|_| KEYCHAIN)?;
                    let refresh = tokens.refresh.as_deref().ok_or(spotify::EXPIRED)?;
                    preferences::write("library-linked", "yes")
                        .map_err(|_| "Could not save your library preference.")?;
                    if cx
                        .update(|cx| {
                            cx.write_credentials(SERVICE, &login.client, refresh.as_bytes())
                        })
                        .await
                        .is_err()
                    {
                        let _ = preferences::write("library-linked", "");
                        return Err(KEYCHAIN);
                    }
                    this.update(cx, |p, _| p.library.linked = true)
                        .map_err(|_| KEYCHAIN)?;
                    tokens
                } else if let Some(tokens) = cached {
                    tokens
                } else {
                    let (client, refresh) = cx
                        .update(|cx| cx.read_credentials(SERVICE))
                        .await
                        .map_err(|_| KEYCHAIN)?
                        .ok_or(spotify::EXPIRED)?;
                    let tokens = spotify::refresh(&client, &refresh).await?;
                    if let Some(new) = &tokens.refresh {
                        cx.update(|cx| cx.write_credentials(SERVICE, &client, new.as_bytes()))
                            .await
                            .map_err(|_| KEYCHAIN)?;
                    }
                    tokens
                };
                tokens.refresh = None;
                let page = spotify::playlists(&tokens.access, offset).await?;
                Ok((tokens, page))
            }
            .await;
            if matches!(result, Err(spotify::EXPIRED)) {
                let _ = cx.update(|cx| cx.delete_credentials(SERVICE)).await;
                let _ = preferences::write("library-linked", "");
            }
            let _ = this.update(cx, |p, cx| {
                let library = &mut p.library;
                library.waiting = false;
                library.busy = None;
                match result {
                    Ok((tokens, page)) => {
                        library.page = Some(page);
                        library.access = Some(tokens);
                        library.message = None;
                        if signing_in && p.page == Page::Library {
                            p.navigate(Page::Home);
                        }
                    }
                    Err(e) => {
                        if e == spotify::EXPIRED {
                            *library = Self::default();
                        }
                        library.message = Some(e);
                    }
                }
                cx.notify();
            });
        }));
    }
}
