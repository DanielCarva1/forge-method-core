# Repository agent instructions

## Orchestration and continuity agreement

Before resuming work, and after every context compaction or context reset, read
`docs/agents/orchestration.md`. For desktop work, also read the latest session
checkpoint in `apps/desktop/README.md`. The parent agent owns model routing,
integration, verification, and honest cost reporting; the human should not have
to manage subagents or open separate chats. These are operating instructions,
not a replacement for Forge runtime authority or the development plan.

## Agent skills

### Issue tracker

Work items live in GitHub Issues for `DanielCarva1/forge-method-core`. The user
discusses and approves the work; the agent writes and publishes the issue only
after that approval. See `docs/agents/issue-tracker.md`.

### Triage labels

Use the repository's existing GitHub labels. A fully specified, approved issue
that an agent can implement receives `ready-for-agent`. See
`docs/agents/triage-labels.md`.

### Domain docs

This is a single-context repository. Read the root `CONTEXT.md` and the relevant decisions indexed in
`docs/adr/README.md` before naming or changing domain concepts. See `docs/agents/domain.md`.

## GitHub publication and authorship

- Do not publish an issue, pull request, release, or other planning artifact
  until the user has accepted its content or explicitly requested publication.
- The agent prepares issue text from the accepted product discussion; do not
  require the user to write the ticket.
- Never add Codex, OpenAI, another AI system, or an AI-generated identity as an
  author or co-author in commits, pull requests, issues, releases, or repository
  metadata.
- Do not add `Co-authored-by` or similar attribution trailers for an AI system.
- Preserve the human maintainer as the project author. Do not rewrite existing
  authorship or contribution history.

## Current documentation and cleanup

`docs/architecture.md` describes the implementation; `docs/development-plan.md`
tracks remaining work; `apps/desktop/design/design-system.md` owns current visual
direction. Keep the desktop README as a short current checkpoint, not a diary.
Remove superseded development assets, screenshots, logs and packages when replaced;
do not retain historical implementations or alternate design folders. If an
authorized deletion cannot finish, move the remainder into root `lixo` and report
it. Preserve user data, credentials and dependencies/caches still in use.
