# Phonaris

Every agent, including subagents, must always load and follow both
[Apollo’s rust-best-practices](.claude/skills/rust-best-practices/SKILL.md) and
[ponytail](.claude/skills/ponytail/SKILL.md) at the start of every task.

Keep GPUI in the root package and Soloist protocol details in crates/soloist.
Run `./scripts/check` for workspace changes. Use `./scripts/demo` for interactive checks without touching live playback.
Report which native targets were exercised. Keep credentials and Soloist runtime files out of the repo.

- [GPUI skill](.claude/skills/phonaris-gpui/SKILL.md) covers view updates, async requests and platform checks.
- [Soloist skill](.claude/skills/phonaris-soloist/SKILL.md) covers CLI behavior, fixtures and error handling.

## Code review

Always delegate code review to a separate subagent that did not implement the change.
After every implementation, use [requesting-code-review](.claude/skills/requesting-code-review/SKILL.md)
to dispatch that reviewer before reporting completion. Give it the original requirements
and the full change, including any uncommitted work.

The reviewer must use [ponytail-review](.claude/skills/ponytail-review/SKILL.md)
and report findings without editing files. The implementer addresses confirmed issues
and reruns the relevant checks.

## Commits and pull requests

Use [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/) for every
commit message and pull request title. Use `type: description` or `type(scope): description`,
for example `fix(soloist): handle missing playback metadata`.

Always use `gh stack` for stacked pull requests. Manually chaining PR bases alone
does not register a GitHub stack.

- Use `gh stack init` and `gh stack add` to build a stack, then `gh stack submit` to publish it.
- For existing unstacked PRs, run `gh stack link` with PR numbers from bottom to top,
  then `gh stack checkout <top-pr-number>` to enable local tracking.
- Verify the stack number, PR order and current branch with `gh stack view --short`
  before reporting the stack as open. Share the GitHub stack URL.
