# Forge architecture

Current implementation, reviewed 2026-10-31. Decisions are recorded in
[ADRs](adr/README.md). Product intent and vocabulary live in [CONTEXT](../CONTEXT.md).

## Components and ownership

| Component | Responsibility | Source |
| --- | --- | --- |
| `forge-core` | Work, revision, delivery and session records; optimistic concurrency; SQLite transactions | `crates/forge-core/src/lib.rs` |
| Native application | Application state, events and ordinary message submission | `apps/desktop/src/main.rs`, `events.rs` |
| GPUI views | Four persistent entities with local presentation state and selective notifications | `panes.rs`, `view.rs` |
| Workspace | Geometry, stacking, shared chrome, themes and native preview clipping | `workspace.rs`, `appearance.rs` |
| Artifact presentation | File selection, image/text decoding, watched previews and HTML WebView | `artifacts.rs`, `media.rs`, `preview.rs` |
| Host adapter | Discovery, connection, protocol transport, history and questions | `host.rs`, `codex_transport.rs`, `history.rs`, `questions.rs` |
| ACP and API connections | ACP v1 transport/history, connection selection and Windows API-key vault | `acp.rs`, `connection.rs`, `connections.rs` |
| Work-record MCP bridge | Bound work tool for ACP hosts; no execution tools | `work_server.rs`, executable `--work-server` mode |
| Execution hosts | Authentication, conversation history, models, tools and actual permissions | Installed Codex, Claude Agent ACP, OpenCode |

The two packages are Rust. GPUI Kit supplies native controls and theme support.
Wry/WebView2 displays HTML artifacts inside the result pane; it does not render
the application shell. SQLite is provided by rusqlite. Do not split these owners
into new services/frameworks without a concrete requirement.

## Independent presentation

Conversation, Result, Conversations and Agreement are distinct GPUI entities,
each with its own Render implementation. The controller publishes only changed
typed view models; it does not construct their content. Conversation retains
question inputs and list state, the navigation/agreement views retain their models
and element state, and Result owns artifact selection, browser, watcher and async
loads. Result's update task is independent of the host-event poller.

Cached GPUI views reuse unaffected siblings' rendering. Work selection, theme,
geometry and shared dependencies can legitimately invalidate multiple views.
They share the UI thread and composed window; expensive file work runs in the
background. The host connection and durable work/session records remain shared
application data, not duplicated per view. See [ADR 004](adr/004-independent-gpui-views.md).

## Work and continuity

1. The person opens a project and describes an outcome in conversation.
2. The agent can use `forge_work` to read/update the agreement and record delivery.
   Small requests do not require a planning ceremony or a call per action.
3. `deliver` saves objective, done-when criteria and delivery atomically against
   the expected revision. Earlier revisions remain in SQLite. An agreement change
   without a new delivery invalidates the previous completion.
4. The app selects delivered artifacts for preview. Rendering an artifact and the
   model's report of checking it are distinct observations.

Before sending a message, Forge persists an uncertain-send marker. Definite host
acceptance clears it. Unknown results are reconciled through the host's history;
reconnection does not blindly resend effects. Drafts and message attachments are
saved independently of work revisions. Keystroke drafts skip the flush and are always
queued to a background writer (newest wins, keystroke order); send, close and switching
conversations flush that queue first. Reads use a second SQLite connection on the same
WAL database, so the 60 ms poll never waits for a write; read-modify-writes stay on the
writer. Do not move draft writes or reads back onto the UI thread's writer lock: under
disk load one write took 14-264 ms. Thread identity and folder are checked
before resuming. There is no second persistent conversation database.

The marker's optional context records a pre-send user-message boundary and expected
text/images. Complete inactive-thread history is reconciled against that boundary,
so an older identical request is not confused with the current one. An accepted
send clears only its matching draft/reference snapshot; a confirmed absence keeps
the draft for an explicit retry. Ambiguous/legacy markers stay blocked until an
explicit human resolution. Reconnection reloads the durable draft into the composer.
Stop/close remains responsive while `turn/start` awaits its response; an interruption
without a known turn ID leaves an uncertain send rather than claiming cancellation.

## Interaction and execution boundaries

The host owns model strategy, tools, subprocesses and permission enforcement.
Forge shows each actual permission request and transmits the explicit response.
Blocking structured questions use the host protocol. Async questions enable the
ordinary composer during the active turn; submitting the answer uses the existing
durable send path. There is no additional question engine or execution queue.

Codex uses app-server stdio and one dynamic tool. ACP v1 hosts use newline-delimited
JSON-RPC and receive the same work-record tool through a stdio MCP server. OpenCode
executes API-backed work for Anthropic, OpenRouter, DeepSeek and Moonshot/Kimi;
Claude Agent ACP uses the installed Claude agent's authentication. Both are
separate installed dependencies. Native settings select the connection and model;
API keys go to Windows Credential Manager and the selected child's environment.
Provider APIs are not called directly by the durable core.

Sessions bind to a host identity (legacy profiles mean Codex). Resuming against a
different connection is blocked. ACP replay renders host history, but an unknown
submission stays pending until explicit resolution because ACP v1 does not supply
the inactive-thread/boundary evidence used by Codex reconciliation. No adapter
automatically replays unknown effects. These protocols need compatibility
maintenance; controlled peers do not certify every model/service version.

Connection setup is shown only for a conversation without a saved host session.
Errors, questions, permissions, setup and references share a scrollable notices
area. The composer stays outside it; long drafts scroll within its two-line growth
limit so notices cannot displace it at the minimum panel height.

## Storage and presentation

`FORGE_DATA_DIR/forge.sqlite3` holds work/revisions/sessions when that environment
variable is set; otherwise the default is `%LOCALAPPDATA%/ForgeNative/forge.sqlite3`.
Layout and appearance preferences are
device-local; theme changes do not rewrite the agreement or layout.
`i18n.rs` holds the process-wide interface language (English or Brazilian
Portuguese, from `FORGE_LANG`, the saved `language` preference or the OS) and the
`tr!`/`tf!` macros that pick the text at render time; the agent's own replies
follow whatever language the person writes in.
User artifacts remain ordinary files in their project. Attachment imports use
background work so large files do not block the composer. HTML previews use a
project-scoped read-only origin, file watching and separate browser cache.
An empty preview observes new HTML/image files in the active project, excluding
hidden and dependency/build directories. It can show work in progress before a
delivery record exists. Once selected, the artifact's watcher drives refreshes
while the host continues working; no second execution loop or model strategy is
introduced. Rapid changes are coalesced with a 600 ms minimum refresh interval.

The result pane also shows observable work during a turn. Codex tool items and
ACP tool-call updates project into a bounded, in-memory activity list; omitted ACP
fields retain their previous values. Tool inputs, outputs and reasoning text are
not copied into this list. Unconfirmed actions remain unconfirmed when the turn
ends or disconnects. Existing file watchers report the most recent supported file
change independently of agent events, including before a preview exists. These
observations do not imply artifact correctness or a validated delivery. There is
no development server, automatic build or additional execution/history system.

The current design system defines Obsidiana, Pintura and Maré, with native controls,
icons, typography, layered surfaces and two local texture assets. The panes can
move, resize, maximize, minimize and reopen. There is no old web frontend to style.

## Verification boundary

The core checks record consistency, not semantic truth. The agent, tools and
person assess whether the result meets the agreement. Completion records do not
certify their own claims. See [readiness](../apps/desktop/READINESS.md) for pending
installation, human-use, failure and accessibility acceptance.
