---
name: phonaris-soloist
description: Extend or troubleshoot Soloist WebSocket playback, Serde and nutype validation, receiver lifecycle and offline fixtures.
---

Keep protocol work in crates/soloist. Check the [WebSocket contract](https://developer.spotify.com/personal/documentation/soloist/reference/websocket-api) and [data directory rules](https://developer.spotify.com/personal/documentation/soloist/reference/command-line) before changing discovery, messages or parsing.

- Use the CLI for installation, key setup, receiver startup and [ctl status](https://developer.spotify.com/personal/documentation/soloist/reference/soloist-ctl). Preserve timeouts, argument arrays and kill-on-drop for owned processes. A running process may have WebSockets disabled.
- Discover ws.addr and ws.port in Soloist's data directory. Connect only to loopback. Keep one async-tungstenite connection per Session and one outstanding control. Never replay a failed control, since a timed-out skip may have succeeded.
- Serialize JSON text commands with serde_json. Use Serde enums for commands, events and playback status. Define domain primitives in domain.rs with nutype and derive Serialize and Deserialize for wire values. Keep typed values through Playback and Control, including position, duration, timestamp, speed, volume, names and Spotify URIs. Convert at display or arithmetic boundaries. Never derive Debug or serialization for ApiKey. Ignore unknown events and extra fields. Read item metadata independently of context and tolerate missing decorations.
- Follow auth_state for Spotify Connect login. Match command_result to the sent control and apply interleaved updates. Query responses arrive as events. Preserve the position anchor across queue and volume updates.
- Keep credentials, raw errors, runtime files and listening data out of source control. Use synthetic fixtures. Run cargo test --locked -p soloist and ./scripts/check. Update examples/demo_receiver.rs in the crate for protocol changes and scripts/demo-bin/soloist for CLI changes. Verify with ./scripts/demo unless live control was requested.
