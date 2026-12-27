# Phonaris

A native GPUI desktop controller for [Spotify Soloist](https://developer.spotify.com/personal/documentation/soloist).
Targets Apple Silicon macOS and x86-64 Linux with Wayland or X11.

## Run without Spotify

Install [rustup](https://rustup.rs/) and load Cargo into your shell with `source "$HOME/.cargo/env"` if needed.
The workspace selects stable Rust with Clippy and rustfmt.

- On macOS, install the Command Line Tools with `xcode-select --install`. GPUI compiles Metal shaders at runtime.
- On Ubuntu 24.04, run `./scripts/linux-deps` to install build dependencies. Running the app also needs a desktop session and a Vulkan-capable driver.

Run `./scripts/demo` to build and open the app with two synthetic tracks. Try Next, Previous and Play/Pause. The script runs a synthetic loopback WebSocket receiver and puts a fake CLI on the app's PATH for this run only.

Run `./scripts/demo --setup` to try onboarding with the fake CLI. Choose **Get Started**, select a Hi-Fi, and paste any single dummy word. Choose **Save and start**, then wait for the connection check. The demo skips the download and simulates device selection. Never use a real key for the demo. Run `./scripts/demo --returning` to simulate a saved key with a stopped receiver.

## TV and desktop controls

Phonaris opens in the widescreen TV layout. Use the arrow keys or **Tab** to move focus, **Enter** or **Select** to choose, and **Esc** or **Backspace** to go back. A mouse click hides the keyboard outline. Choose the logo or press **H** for Home. Home shows recently played tracks and lists playlists from your linked library. Use the arrows beside the playlist heading to browse five at a time. Select a cover to play it through Soloist. Without a linked library, Home shows up to five playlists played during this connection.

Open the gear or press **S** for Settings. Display includes full screen and a session-only dimmer. About describes Phonaris and Spotify Soloist.

**Settings → Storage → Clear cache** removes the artwork cached by Phonaris. Cover requests start when the image enters the visible window. Covers use the highest available Soloist resolution. Phonaris reuses them for up to 24 hours and limits disk usage to 128 MiB.

**Settings → Audio** controls receiver volume and displays the actual stream tier and lossless source bit depth when reported by [Soloist](https://developer.spotify.com/personal/documentation/soloist/reference/websocket-api). To change quality, play a song in Spotify on your phone, open Devices, select Phonaris and tap **Change quality settings**. [Available options depend on the receiving device](https://support.spotify.com/us/article/lossless-audio-quality/). The demo reports Very high for Orbit and Lossless with a 24-bit source for Daybreak.

**TV mode** is checked by default on the welcome screen. Change it there or under **Settings → Display**. Phonaris remembers the choice on this device. TV mode keeps the widescreen player, hides external browser links and disables the mini player and its **M** shortcut. QR login and **Paste key** are available in either mode.

With TV mode off, resize below 840 × 475 for the desktop player.

Contemporary Hi-Fi is the default. Choose Vintage or Millennium during setup, or press **T** in the player to reopen the same selector. Phonaris stores the choice in `~/.config/phonaris/theme`. Each demo uses its own temporary preference.

Your theme applies to setup, Home, the queue, Settings and the player. The playhead advances locally at up to 15 Hz while playing and visible. Click the dial or scale to seek.

**Space** toggles playback, **Q** opens the queue, **↑** and **↓** move focus, **Enter** plays the focused item, **Esc** returns to the player and **R** refreshes the snapshot. The index counts items in the queue window reported by Soloist. With TV mode off, press **M** to switch between the 360 × 80 mini player and the 704 × 264 desktop player.

See [design.md](design.md) for the visual specifications and [assets/fonts](assets/fonts/) for the bundled font licenses.

## Connect to Spotify Soloist

1. Run `cargo run --locked`. Phonaris checks for an existing receiver. If the CLI is missing, choose **Install Soloist**. Phonaris uses curl and tar to download [Spotify’s official build](https://developer.spotify.com/personal/documentation/soloist/reference/downloads-and-updates) into `~/.local/share/phonaris/bin/soloist`. This copy takes precedence over PATH inside Phonaris.
2. Scan the QR code or, with TV mode off, choose **Get API key** to open the [Soloist dashboard](https://developer.spotify.com/dashboard/soloist) with a Premium account. The QR code opens the dashboard and contains no credentials. Generate and copy your key to the device running Phonaris, then choose **Paste key** or press **Cmd/Ctrl+V** and **Save and start**. Soloist saves the key using `setup-api-key` over standard input. On later launches, Phonaris connects to a running receiver or tries the saved key automatically.
3. In Spotify on the same network, select **Phonaris** from the devices menu if prompted. Phonaris listens for login events while waiting for device selection. Saving a key alone does not confirm login.

Phonaris starts its receiver with a loopback WebSocket and stops it when the window closes. An existing external receiver stays under your control. Start it with `soloist --device-name Phonaris --ws 127.0.0.1:0` using the default data directory. Stop it before changing the key. Playback and queue changes arrive over the persistent [Soloist WebSocket API](https://developer.spotify.com/personal/documentation/soloist/reference/websocket-api). Use **R** to request a fresh snapshot.

## Link your playlists

[Spotify Soloist](https://developer.spotify.com/personal/documentation/soloist/reference/websocket-api) supplies playback metadata. Listing saved playlists needs [separate read access through the Spotify Web API](https://developer.spotify.com/personal/documentation/web-api/tutorials/read-playlists).

1. Create a Web API app in the [Spotify Developer Dashboard](https://developer.spotify.com/dashboard) with the redirect URI `http://127.0.0.1:8888/callback`. Spotify permits a [dynamic loopback port with PKCE](https://developer.spotify.com/personal/documentation/web-api/concepts/redirect_uri).
2. Copy the app’s **Client ID**. In Phonaris press **H** and choose **Link library → Paste client ID**. Keep the client secret private. The Soloist key is only for playback setup.
3. Choose **Sign in with Spotify**. In TV mode choose **Copy sign-in link** and paste it into a browser on the computer running Phonaris. Sign in with the Spotify account you use for playback and approve private and collaborative playlist reading.

Phonaris remembers the link using the system keychain. Anyone using this receiver can browse the linked playlists. Use **Home → Library** or **Settings → Connection → Playlist library** to refresh or unlink the library. Unlink before switching accounts. The demo uses a synthetic playlist library and skips Spotify authorization and keychain access.

## Development

```sh
cargo fmt --all
cargo test --locked -p soloist
./scripts/check
```

The check script runs formatting verification, Clippy with warnings denied, workspace tests and a native build. CI runs it on both architectures. Backend tests need no graphical session or account. Keep Cargo.lock under version control. Renovate uses the repository configuration in `renovate.json` to bump dependency ranges.

The root package owns the GPUI window and interaction state. The independent `crates/soloist` library owns receiver setup, WebSocket discovery, commands and event decoding. Serde decodes typed events and commands. The nutype definitions in `crates/soloist/src/domain.rs` validate playback values, metadata and Spotify URIs during deserialization. See [CLAUDE.md](CLAUDE.md) for the repository skills.
