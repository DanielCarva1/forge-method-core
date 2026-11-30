# Forge development plan

Current direction reaffirmed by the maintainer on 2026-10-26. The minimal Rust
core and GPUI interface are implemented. Current priority, clarified by the
maintainer on 2026-10-31, is product polish and removal of obsolete or redundant
elements. See [architecture](architecture.md) and [ADRs](adr/README.md).

The four main presentation areas now have separate GPUI entities and selective
updates (ADR 004). Focused rendering, simultaneous-update, geometry, keyboard and
native-preview checks distinguish this implementation from merely floating panes.
Automated creation/revision now passes with both controlled host events and the
real signed-in host, including a rendered chat image, revised WebView2 content and
graceful reconnect. It uses a disposable project and no manual desktop operation.
Broader performance and independent-user acceptance remain below.

## Product outcome

A person can turn an idea into an inspectable result through conversation, with
help understanding decisions, relevant omissions and the next useful step. The
person and agent share an outcome and definition of done. The agent chooses its
method and explains uncertainty. Small requests remain small.

## Current focus

Use existing regression coverage for concrete changes; do not make repeated
installation/login/creation journeys the default next step. Recorded acceptance
limits remain limits, not automatic development blockers.

- Connection/recovery presentation now distinguishes existing sessions from
  first-use setup. Notices scroll separately from the composer, including at
  the minimum panel height and with a long draft.
- Observable work now appears beside the existing live preview: bounded recent
  Codex/ACP actions and file-change observations, with waiting/interruption states.
  Controlled UI/adapter/native-preview checks cover the simple implementation.
  Development servers and automatic builds are outside this accepted scope.
- Review redundant controls, copy, documentation and old development helpers.
  Remove items with demonstrated replacement or no remaining use; retain useful
  coverage and active assets. The manually assisted login fixture and duplicate
  executable picker were replaced by an unattended connection check and a shared
  connection editor. Do not restore a manual screenshot/click-file workflow.

## Additional providers

The maintainer requires support beyond GPT: Claude, OpenRouter, DeepSeek, Kimi
and other providers, through both installed agents and API keys. Source now has
Codex and ACP v1 adapters, a native connection editor, a Windows key vault and a
bound work-record MCP bridge. Claude Agent ACP serves the installed-agent path;
OpenCode serves Anthropic, OpenRouter, DeepSeek and Moonshot/Kimi APIs. Both must
be installed separately. Controlled protocol, permission and recovery tests pass;
live model execution across these providers remains unverified. ACP unknown sends
require explicit resolution after replay; no automatic acceptance guess or resend.
See [context](../CONTEXT.md#provider-direction).

## Other acceptance limits

| Slice | Finish condition |
| --- | --- |
| Broaden installed acceptance | Creation/revision, three themes, visible interactive HTML and chat/result images were inspected on D:. Complete remaining layout, decision and accessibility cases only as needed for concrete changes. |
| First use | Clean-machine installation and successful login through the app reach a first conversation without shell commands or developer help. |
| Recovery | Ten controlled native E2E failure paths now pass with receiver-side non-replay counts, preserved files/drafts/images and durable reconciliation. Source fixes are now installed; three installed controlled-host cases also passed, including forced Forge termination after lost acknowledgement. Validate actual provider auth/quota recovery, termination during real-provider execution and OS failure without duplicate execution. |
| Usability and performance | Actual DPI, keyboard/assistive-technology and representative hardware checks establish usable controls and responsive input, including the default disk profile. |
| Independent acceptance | A person outside development completes creation, revision, interruption and resumption with a useful deliverable. |

[READINESS](../apps/desktop/READINESS.md) owns detailed acceptance status.
The [desktop checkpoint](../apps/desktop/README.md) owns the immediate next action.
Do not turn this development sequence into a runtime workflow imposed on users.

## Scope control

A mechanism must serve an observed product need: agreement, continuity, host
interaction or inspectable delivery. Prefer libraries and direct functions.
No mandatory phases, evaluator registry, provider framework, model-specific
strategy, per-tool ledger or second sandbox. Contextual guidance can call out a
missing consideration without encoding a universal checklist.

Keep only current assets and documentation. Remove superseded code and dedicated
consumers rather than adding an unused fallback. Tests are focused on the changed
behavior; full suites need explicit instruction. Publication remains separate.
