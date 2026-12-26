---
name: phonaris-gpui
description: Implement or debug Phonaris GPUI views, window lifecycle, and asynchronous playback interactions on macOS and Linux.
---

Start in src/main.rs. Match APIs to the locked gpui and gpui_platform versions. Check their local Cargo registry examples (hello_world.rs, testing.rs, on_window_close_quit.rs) when examples online differ.

- Render from Player state. Keep process work in crates/soloist. Run the future on the background executor and update through the weak entity on the foreground executor. Closing the window during a request is normal.
- Preserve one in-flight request per player. Read the snapshot after a successful control. If adding polling, avoid overlapping the control and overwriting a newer response.
- Run ./scripts/demo and check that Pause becomes Play, Next shows Daybreak and Previous returns to Orbit. Try the minimum window size and a long title. The demo changes PATH only for its child.
- For platform changes, retain the macOS runtime shader feature and both Linux display backends. Distinguish a successful link from a graphical session test in the report.
