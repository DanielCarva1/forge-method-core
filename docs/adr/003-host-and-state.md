# ADR 003 Host execution and transactional product state

Status: accepted direction. Recorded 2026-10-26 from the minimal implementation
and its accepted continuity and permission boundaries.

## Context

The host already owns model execution, tools, credentials, conversation history
and permissions. Duplicating those responsibilities would create competing state,
execution and recovery authorities.

## Decision

Integrate the installed Codex app-server over stdio through a concrete adapter.
Expose one work-record tool. Keep model/tool execution and actual permissions
with the host. Show permission requests and transmit explicit human decisions.
Questions use the host protocol; async replies reuse ordinary durable submission.

Updated 2026-10-31: the maintainer requires both installed agents and API providers,
including Claude, OpenRouter, DeepSeek and Kimi. Keep Codex's adapter and add ACP v1
for Claude Agent ACP and OpenCode. OpenCode remains the execution host for API
connections; Forge does not add its own model/tool loop. Its native connection
editor selects the host/provider/model, and Windows Credential Manager stores
keys supplied by the person. No key belongs in preferences or work records.
The work-record tool is exposed to these agents through a bound stdio MCP bridge.

Sessions add an optional host identity; legacy sessions default to Codex. A
connection mismatch blocks resume and asks for the original connection or a new
conversation. ACP v1 history replay does not establish the insertion boundary and
inactive-thread evidence used by the Codex adapter. After an unknown ACP send,
keep the pending marker for explicit human resolution even when replay succeeds.
Never guess acceptance or automatically resend. Permission replies select only
allow-once/reject-once, or cancellation; client filesystem/terminal capabilities
are not advertised. Execution and actual permission enforcement remain with the
installed agent. Model/provider changes need ordinary adapter compatibility work.

Persist product records in SQLite through rusqlite. Save revised objectives,
done-when criteria and delivery together in one transaction with optimistic
revision checks. Save drafts, references and uncertain-send state separately.
Validate conversation identity/folder on resume and consult host history rather
than storing a second transcript. Never automatically replay an effect whose
result is unknown.

Updated 2026-10-27: an uncertain submission includes optional reconciliation
context: the last observed user-message ID and the expected text/image references
plus the attachment snapshot. Store it atomically with the pending marker before
writing `turn/start`. On resume, validate the conversation/folder, require an
inactive thread and read all history pages before reconciling. One matching user
message after that boundary confirms acceptance; none allows the draft to remain
available for an explicit retry. Older identical text is not confirmation.
Missing boundaries, conflicting history, failed reads and legacy markers without
context remain unresolved. Do not replay them automatically. Explicit human
resolution distinguishes already received from not received and never submits.

Confirmed acceptance clears only the matching draft/attachment snapshot, keeping
new edits. Reconnect refreshes the composer from durable state even if the UI lost
the acknowledgement event. Interrupt/close commands are serviced while a send is
awaiting acknowledgement; without a known turn ID, close the connection and retain
the uncertain-send marker for reconciliation. This is submission integrity, not a
second model scheduler or a guarantee about provider-internal tool retries.

SQLite owns transactional recovery. Forge does not add a WAL, scheduler, sandbox,
universal provider framework or event-sourcing platform. Project artifacts remain
ordinary files. UI geometry/preferences are device-local presentation state.

## Consequences

The host protocol needs maintenance when it changes. Database consistency does
not certify the semantic correctness of a delivery. Restart and failure tests
must distinguish confirmed host acceptance, rejection and unknown effects.
Deleting development history must not delete user projects, credentials or the
product's agreement revisions and conversations.

Recovery E2E uses the native controller/input, production adapter and real stdio
to a separate controlled Rust host process. Peer-side acceptance/effect counters
prove client non-replay across the injected failure cases; no remote account or
manual desktop operation is required. See CONTRIBUTING for the `Recovery` area.

See [architecture](../architecture.md) for current component ownership.
