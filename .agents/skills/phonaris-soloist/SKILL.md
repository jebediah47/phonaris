---
name: phonaris-soloist
description: Extend or troubleshoot Phonaris playback commands, Soloist CLI discovery, JSON decoding, and offline fixtures.
---

Work in crates/soloist. Check the [ctl contract](https://developer.spotify.com/personal/documentation/soloist/reference/soloist-ctl) and [event schemas](https://developer.spotify.com/personal/documentation/soloist/reference/websocket-api) before changing arguments or parsing.

- Use typed controls and argument arrays. Keep the timeout and kill-on-drop behavior. Never replay a failed control automatically, since a timed-out skip may have succeeded.
- A successful ctl status can mean only that the daemon exists. For playback, check WebSocket startup, shared data directory and Spotify Connect login. Let Soloist handle its own credentials.
- Decode item metadata independently of context and tolerate absent decorations. Map exit codes to safe messages. Use synthetic fixtures so logs, keys and listening data stay out of source control.
- Exercise the changed contract with cargo test --locked -p soloist. Update scripts/demo-bin/soloist for new UI commands and verify with ./scripts/demo. Use the fake for playback changes unless live control was requested.
