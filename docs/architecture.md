# Forge architecture

Current implementation, reviewed 2026-10-26. Decisions are recorded in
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
| Codex host | Authentication, conversation history, models, tool execution and real permissions | External installed host |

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
saved independently of work revisions. Thread identity and folder are checked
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

The current integration uses installed Codex app-server over stdio and one dynamic
tool. This API requires compatibility maintenance. Host errors are translated into
useful next actions without silently retrying side effects or broadening access.

## Storage and presentation

`FORGE_DATA_DIR/forge.sqlite3` holds work/revisions/sessions when that environment
variable is set; otherwise the default is `%LOCALAPPDATA%/ForgeNative/forge.sqlite3`.
Layout and appearance preferences are
device-local; theme changes do not rewrite the agreement or layout.
User artifacts remain ordinary files in their project. Attachment imports use
background work so large files do not block the composer. HTML previews use a
project-scoped read-only origin, file watching and separate browser cache.
An empty preview observes new HTML/image files in the active project, excluding
hidden and dependency/build directories. It can show work in progress before a
delivery record exists. Once selected, the artifact's watcher drives refreshes
while the host continues working; no second execution loop or model strategy is
introduced. Rapid changes are coalesced with a 600 ms minimum refresh interval.

The current design system defines Obsidiana, Pintura and Maré, with native controls,
icons, typography, layered surfaces and two local texture assets. The panes can
move, resize, maximize, minimize and reopen. There is no old web frontend to style.

## Verification boundary

The core checks record consistency, not semantic truth. The agent, tools and
person assess whether the result meets the agreement. Completion records do not
certify their own claims. See [readiness](../apps/desktop/READINESS.md) for pending
installation, human-use, failure and accessibility acceptance.
