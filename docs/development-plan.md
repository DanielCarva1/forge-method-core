# Forge development plan

Current direction reaffirmed by the maintainer on 2026-10-26. The minimal Rust
core and GPUI interface are implemented. The next work improves the human journey
and completes acceptance; it does not restart the former migration or governance
architecture. See [architecture](architecture.md) and [ADRs](adr/README.md).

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

## Remaining work

| Slice | Finish condition |
| --- | --- |
| Broaden installed acceptance | Creation/revision, three themes, visible interactive HTML and chat/result images were inspected on D:. Complete remaining layout, decision and accessibility cases only as needed for concrete changes. |
| Independent creation journey | The developer-operated book-fair creation/revision passed the observed path. A person outside development must complete an equivalent journey without technical intervention. |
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
