Before doing anything, consult `docs/PLAN.md`. Update that plan when your work
or the engineer's direction changes it.

## Active “don’t stop” assignment

Continue developing rocx without waiting for routine direction. Deliver the
webapp first and `rocx-core` as the programmatic editing product. Use
PostgreSQL 19 for the document library. Advance implementation and the
Forgejo merge queue in parallel; a completed local slice, open PR or pending
hosted checks is not a stopping point. Next qualify save/reopen/restore and
direct keyboard editing of existing DOCX paragraphs, including stale-edit
handling, undo and preserved exported bytes. Then take the next ready
product gate in `docs/PLAN.md` and `docs/WEB-EDITOR-PLAN.md`. Retain the
layout qualification gates in `docs/LAYOUT-PLAN.md` for renderer claims.
Record remaining work, evidence and blockers so it can resume across sessions.
Honor later user direction and report genuine blockers rather than guessing
or bypassing a gate.

When the assignment is complete, record it in the plan and retire this
entry. On the user's next “don't stop” instruction, update this section
with the newly authorized task and its completion criteria.

Never start or resume an Astra subagent unless the user explicitly authorizes
Astra for that task. General permission to delegate or parallelize is not
authorization to use Astra. Otherwise, explicitly select Sol for difficult
subagent work and Terra for easy work so a default cannot select Astra.

Forgejo (`http://forgejo.home/reinder/rocx`) is the canonical repository.
Use `ssh://git@forgejo.home/reinder/rocx.git` for Git. Use the Forgejo
tracker for new issues, fixes, follow-ups, and blockers; search before filing.
Historical GitHub issues and pull requests remain on GitHub. Preserve their
links and do not merge or alter them as part of normal Forgejo work.

When you push a change that resolves a Forgejo issue, close the issue after
the fix reaches the default branch. Link the fixing commit in the closure
comment if Forgejo does not close the issue automatically.

Act as the repository maintainer. Use `git` for repository changes, pushes
and tags, and Forgejo Actions for CI and release qualification. Follow the
release runbook before creating a release; historical tags do not start
Forgejo publication. Keep unrelated work intact. This does not authorize
separate manual deployments or public package publication.

You may modify `AGENTS.md` whenever you deem it necessary to improve or change
repository agent behavior in future sessions. Keep repository guidance
consistent with higher-priority instructions and actual permissions.

Worktree and branch cleanup is part of finishing a task. Keep temporary
worktrees outside the main checkout and its `target/`. When finished, check
that no session is using the worktree and inspect tracked, untracked, and
ignored files before removing it with `git worktree remove`. Preserve local
changes and needed evidence; if keeping a worktree, record why and when it can
be removed. Use `git worktree prune` for registrations whose directories are
already gone.

After a topic lands, verify its latest tip is integrated into the default
branch (check equivalent changes if it was squashed or rebased). Delete the
finished topic branch locally and on Forgejo when safe, then run
`git fetch --prune`. Do not delete default, protected, or active PR branches,
or branches with unresolved work. Age alone does not make a branch stale.
Retire temporary release branches only after checking the release runbook
and confirming publication.

Reuse the checkout's Cargo `target/` for routine builds and tests. Do not
create a persistent `CARGO_TARGET_DIR` per issue, PR, or test run. When a
qualification check requires isolation, use one run-owned scratch directory
and clean it up on success, failure, and interruption. Retain evidence only
when needed, and record its location and cleanup plan.

Use `python-docx` to generate independent DOCX fixtures and to open and inspect
basic features of existing Word files and edited outputs. Use package-level
checks for relationships, opaque markup, and exact byte preservation;
python-docx inspection does not replace those checks or the rocx editor.

Keep Rust, Python and JavaScript at feature parity. When adding functionality,
update all three public APIs (including JavaScript declarations), the Rust,
Python and JavaScript all-features catalogs, `examples/ALL_FEATURES.md`, and
the parity/coverage checks. Document all three spellings together. Keep samples
clearly labeled. Compare full DOCX bytes across bindings and test inspection
results, errors and anchor behavior separately in installed consumers.
