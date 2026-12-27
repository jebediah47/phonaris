# Phonaris

![Three Phonaris receiver designs in black aluminum, brushed silver and warm champagne](docs/images/phonaris-hi-fi.jpg)

Phonaris turns a Mac or Linux computer connected to a TV into a hi-fi receiver for Spotify. Pick a record on your phone, select your **Phonaris** receiver in Spotify, and follow the playhead from across the room. The native player uses [Spotify Soloist](https://developer.spotify.com/personal/documentation/soloist).

[Install](#install) · [Try the demo](#try-the-demo) · [Connect Spotify](#connect-spotify) · [Player controls](#player-controls) · [Development](#development) · [Original design board](design.svg)

## Install

Download your package from [GitHub Releases](https://github.com/jebediah47/phonaris/releases/latest). For updates, download and install the new package.

- **Apple Silicon Mac** — Open `Phonaris-arm64.dmg` and drag Phonaris to Applications. This build is ad hoc signed and has not been notarized by Apple. Gatekeeper may block first launch.
- **x86-64 Linux** — With Flatpak installed, run `flatpak install --user ./Phonaris-x86_64.flatpak` in the download directory. Launch it from the applications menu or run `flatpak run io.github.jebediah47.Phonaris`. Use a Vulkan-capable driver and a desktop with PulseAudio or PipeWire's PulseAudio support.

Open Phonaris and [connect Spotify](#connect-spotify). The Flatpak keeps its own receiver and settings inside the sandbox. Each installation downloads [Soloist from Spotify](https://developer.spotify.com/personal/documentation/soloist/reference/downloads-and-updates) separately. Soloist builds expire after 90 days.

## Choose your receiver

| Contemporary Hi-Fi · 2026 | Vintage Hi-Fi · 1976 | Millennium Hi-Fi · 2001 |
| :--- | :--- | :--- |
| ![Contemporary player with a mint playhead](assets/modern-preview.jpg) | ![Vintage player with an amber tuning scale](assets/vintage-preview.jpg) | ![Millennium player with a blue digital display](assets/millennium-preview.jpg) |
| A mint playhead glides along a fine ruler on charcoal. | A red needle marks the time on a backlit dial above beveled transport keys. | A segmented clock and an ice-blue progress bar light up the dark display. |

Press **T** to open **Settings → Appearance**. Select a theme to apply it immediately while staying in Settings. Phonaris remembers your selection.

## Try the demo

The demo opens with two sample tracks and runs independently of your Spotify account or live playback.

Install [Rust with rustup](https://rustup.rs/) and the build tools for your platform.

- **Apple Silicon Mac** — Install the Command Line Tools with `xcode-select --install`.
- **x86-64 Linux** — On Ubuntu 24.04, run `./scripts/linux-deps` from the repository. Use a Wayland or X11 desktop with a Vulkan-capable driver.

Start the demo from the repository root.

```sh
./scripts/demo
```

Press **Space** to pause or resume. Click the dial to seek, or open the queue with **Q** and press **Enter** on a track to play it. To try the welcome and pairing screens, launch `./scripts/demo --setup` and enter a dummy word as the key.

Run `./scripts/demo --artwork` to open Home and log artwork fetches and disk hits. Swipe through the playlist shelf, open Now Playing, and return Home. Quit Phonaris to restart with the same demo cache.

## Connect Spotify

1. Open Phonaris or run `cargo run --locked` from the repository root for a source build. Phonaris connects to an existing Soloist receiver or guides you through setup. Choose **Install Soloist** if prompted.
2. Scan the setup QR code and generate a Soloist key with your Spotify Premium account. On the computer running Phonaris, choose **Paste key**, then **Save and start**. [Soloist dashboard](https://developer.spotify.com/dashboard/soloist)
3. Open Spotify on the same network, play a track, and choose the device name shown during setup. The default name includes a short suffix. The player shows the current track and artwork.

Open **Settings → Connection → Device name → Rename** to choose a different name. Saving restarts the receiver. Select the new name in Spotify’s Devices menu to resume playback.

<details>
<summary><strong>Browse your saved playlists on Phonaris</strong></summary>

Home shows recently played tracks and playlists. Use the arrow buttons, swipe horizontally, or move focus along the playlist shelf to browse. Open a cover to browse the playlist, then select a track or **Play**. Without a linked library, Home shows up to five playlists played during this connection. To browse your saved playlists too, link your Spotify library once.

1. Create a Web API app and register `http://127.0.0.1:8888/callback` as its redirect URI. [Spotify Developer Dashboard](https://developer.spotify.com/dashboard)
2. Copy the app’s **Client ID**, press **H** in Phonaris, and choose **Link library → Paste client ID**.
3. Choose **Copy sign-in link** and open it in a browser on the computer running Phonaris. Use the same Spotify account you use for playback and approve access to playlists, Liked Songs, and playback control.

The playlist cover and controls stay in place as you scroll. **Shuffle** queues up to 50 playable tracks sampled from the full set of loaded tracks, even during a search. The equalizer marks the current track and stops when paused.

Choose **Search** inside a playlist to find a track by title, artist or album. Type on your keyboard, or enable **Settings → Display → On-screen keyboard** to select letters with a remote. The on-screen keyboard is off by default. **Done** keeps the results visible, and **Clear** restores the full list where you left off.

**Liked Songs** is first on the Home shelf. Open it to browse and search your Spotify saved tracks. Choose **Play** to start from the top, or select a track to start there. Playback queues up to 50 loaded songs in saved order. Relink an existing library if Spotify asks for saved-track access.

Anyone using this receiver can browse the linked playlists. Spotify limits track access for some playlists, including editorial playlists. **Play** remains available. To start at a track on an external receiver, launch it with the unique device name shown in **Settings → Connection**. Use **Home → Library** or **Settings → Connection → Playlist library** to refresh or unlink the library. Unlink before switching accounts.

</details>

## Player controls

Phonaris opens in a widescreen window. Use the arrow keys or **Tab** to move, **Enter** to select, and **Esc** to go back. In Settings, **Up** and **Down** browse categories, **Right** enters their controls, and **Left** returns to the category list. Turn on **Settings → Display → Full screen** to fill the TV.

Drag the scrollbar or click its track to move through content that overflows. Use **Page Up**, **Page Down**, **Home**, and **End** to scroll vertically with a keyboard.

| Key | Action |
| --- | --- |
| **Space** | Play or pause outside Settings, select the focused control in Settings |
| **H** | Open Home |
| **Q** | Open the queue |
| **T** | Open Appearance settings |
| **S** | Open Settings |

Open **Settings → Audio** to adjust receiver volume and see the stream quality Soloist reports. To change playback quality, select Phonaris in Spotify’s devices menu and choose **Change quality settings**.

**Settings → Storage → Clear cache** removes cached artwork. Phonaris starts cover requests as images enter the visible window and uses the highest available Soloist resolution for Now Playing. Covers are reused for up to 24 hours, with a 128 MiB disk cache.

## Development

Clone the repository and enter the Rust workspace.

```sh
git clone https://github.com/jebediah47/phonaris.git
cd phonaris
```

Install the [demo prerequisites](#try-the-demo) for your platform, then run `./scripts/demo` to build and open a local player with sample tracks. Close the window and rerun the command after an edit to see your changes.

- **Working on the player?** Start with [src/receiver.rs](src/receiver.rs) for the widescreen player view and [src/theme.rs](src/theme.rs) for the three hi-fi themes.
- **Working on the receiver?** The [Soloist crate](crates/soloist/src/) handles receiver setup and WebSocket communication. Run `cargo test --locked -p soloist` to test it on its own.

Before opening a pull request, run `./scripts/check` from the repository root. It checks formatting, runs Clippy and the workspace tests, and builds the app for your platform.

### Packaging

Push a `release/*` branch to build and verify both packages in [GitHub Actions](.github/workflows/release.yml). Pushing a version tag such as `v0.1` publishes both packages and `SHA256SUMS` to GitHub Releases after both jobs pass.

On Apple Silicon, install `cargo install cargo-packager --locked --version 0.11.8` and run `cargo packager --release`. The app and DMG appear in `target/release`.

On x86-64 Linux, use Flatpak, flatpak-builder, uv and the Flathub remote. From the repository root, run the workflow's **Generate offline Cargo sources** command, then build the bundle.

```sh
flatpak-builder --user --install-deps-from=flathub --default-branch=stable \
  --repo=target/repo target/flatpak packaging/io.github.jebediah47.Phonaris.yml
flatpak build-bundle target/repo target/Phonaris-x86_64.flatpak \
  io.github.jebediah47.Phonaris stable --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo
```
