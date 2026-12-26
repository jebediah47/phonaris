# Phonaris

Every agent, including subagents, must always load and follow both
[Apollo’s rust-best-practices](.claude/skills/rust-best-practices/SKILL.md) and
[ponytail](.claude/skills/ponytail/SKILL.md) at the start of every task.

Keep GPUI in the root package and Soloist protocol details in crates/soloist.
Run `./scripts/check` for workspace changes. Use `./scripts/demo` for interactive checks without touching live playback.
Report which native targets were exercised. Keep credentials and Soloist runtime files out of the repo.

- [GPUI skill](.claude/skills/phonaris-gpui/SKILL.md) covers view updates, async requests and platform checks.
- [Soloist skill](.claude/skills/phonaris-soloist/SKILL.md) covers CLI behavior, fixtures and error handling.
