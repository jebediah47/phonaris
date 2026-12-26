# Phonaris

A native GPUI desktop controller for [Spotify Soloist](https://developer.spotify.com/personal/documentation/soloist).
Targets Apple Silicon macOS and x86-64 Linux with Wayland or X11.

## Run without Spotify

Install [rustup](https://rustup.rs/) and load Cargo into your shell with `source "$HOME/.cargo/env"` if needed.
The workspace selects stable Rust with Clippy and rustfmt.

- On macOS, install the Command Line Tools with `xcode-select --install`. GPUI compiles Metal shaders at runtime.
- On Ubuntu 24.04, run `./scripts/linux-deps` to install build dependencies. Running the app also needs a desktop session and a Vulkan-capable driver.

Run `./scripts/demo` to build and open the app with two synthetic tracks. Try Next, Previous and Play/Pause. The script puts a fake CLI on the app's PATH for this run only.

## Connect to Spotify Soloist

1. [Install Soloist](https://developer.spotify.com/personal/documentation/soloist/reference/downloads-and-updates) separately and put `soloist` on PATH. Follow Spotify's setup instructions and use `soloist setup-api-key` for the first run.
2. Start the receiver with `soloist --ws 127.0.0.1:0`. Keep it running and choose it as the playback device in Spotify Connect.
3. In a second terminal under the same user, verify `soloist ctl now --json`, then run `cargo run --locked`.

Phonaris uses [local CLI discovery](https://developer.spotify.com/personal/documentation/soloist/reference/soloist-ctl) with the default data directory. Soloist owns authentication, audio and daemon lifetime. The window reads playback on launch, after controls and on Refresh. Use Refresh for changes made in Spotify.

## Development

```sh
cargo fmt --all
cargo test --locked -p soloist
./scripts/check
```

The check script runs formatting verification, Clippy with warnings denied, workspace tests and a native build. CI runs it on both architectures. Backend tests need no graphical session or account. Keep Cargo.lock under version control. Renovate uses the repository configuration in `renovate.json` to bump dependency ranges.

The root package owns the GPUI window and interaction state. The independent `crates/soloist` library owns command execution, timeouts, errors and snapshot decoding. See [CLAUDE.md](CLAUDE.md) for the repository skills.
