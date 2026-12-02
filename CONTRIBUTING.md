# Contributing

Read [context](CONTEXT.md), the relevant [ADRs](docs/adr/README.md), the
[development plan](docs/development-plan.md) and the current
[desktop checkpoint](apps/desktop/README.md). Preserve unrelated pending work.

## Focused verification

Use the existing Cargo target directory; do not create a cache per task. Inspect
`cargo metadata --no-deps --locked --offline --format-version 1` to find it.
Check only the affected package/target, then execute the relevant named test:

```powershell
cargo check -p forge-desktop --bin forge-desktop --locked --offline
cargo test -p forge-desktop --lib attachments::tests::images_are_multimodal_inputs_and_missing_files_are_not_silently_omitted --locked --offline -- --exact
```

That test is an example for attachment changes, not a universal gate. Core changes
use `-p forge-core --lib` and the affected test name. A filter selecting zero tests
is a failed verification. Use scoped Clippy when needed. Formatting uses
`cargo fmt --all -- --check`; it does not execute the workspace test suite.

Do not run unfiltered crate or workspace test suites without explicit human
instruction. CI has named smoke checks; those are not proof of complete acceptance.
Documentation-only changes need reference/content checks, not Rust builds.

Native/host tests are separate and may require a GPU, disposable profile and
signed-in host. Run only the exact selected test; real model turns consume usage.
Never use a production project as a test fixture or relax host permissions to pass.

## Desktop UI automation

Use PowerShell 7 and the native runner for routine UI regression checks:

```powershell
./scripts/test-desktop.ps1
./scripts/test-desktop.ps1 -Area Layout
./scripts/test-desktop.ps1 -Area Independent,Conversation
./scripts/test-desktop.ps1 -Area Connection
./scripts/test-desktop.ps1 -Area Providers
./scripts/test-desktop.ps1 -Area Preview
./scripts/test-desktop.ps1 -Area Journey
./scripts/test-desktop.ps1 -Area LiveJourney
./scripts/test-desktop.ps1 -Area Recovery
```

The default is ten named checks, not the whole Rust suite. Select areas relevant
to a change: `Independent` measures rendering isolation and interleaved updates;
`Layout` exercises pointer movement, all eight resize handles, reset and themes;
`Conversation` exercises keyboard submission and pending interactions;
`Models` exercises the model dropdown, direct selection, dismissal and draft preservation;
`Activity` checks observable agent actions, interruption, preview/draft preservation and small-pane layout;
`Connection` checks first-use versus existing-session guidance, long notices in
small panels, editing a preserved draft without replay and login cancellation.
It replaces the manually assisted screenshot/click-coordinate login harness;
it does not claim successful real browser authentication. `Providers` builds a
controlled ACP subprocess and checks allow-once/deny-once, interruption and
history replay with unknown sends still blocked. It runs without graphics,
provider accounts or model calls. `Preview`
uses real WebView2 in a hidden, unfocused native window, including file refresh,
CSS/JavaScript, overlapping panes and clipping. Preview needs Windows graphics
and the WebView2 runtime; `Independent`, `Layout`, `Conversation`, `Models`, `Activity` and `Connection` use GPUI's
simulated test platform.

`Journey` exercises creation and revision together in a hidden native window:
new work, asynchronous image import, Enter submission, actual colored pixels in
the chat image, a native click opening the image in Result, rendered HTML/CSS,
working JavaScript, automatic revised preview, durable delivery, the same
work/thread/artifact, a byte-preserved second file and reconnect with image history
and an unsent draft. Controlled host events and files make this repeatable without
model usage. It is not a production transport or model test.

`LiveJourney` is excluded from the default and CI. Explicit selection runs the
same journey through the production host connection and uses two model turns with
the existing signed-in account. It additionally checks the model's description of
the attached image. No permission request is automatically granted; a requested
decision, authentication failure, missing delivery or timeout fails visibly.
Use it when validating real host integration, not on every layout change. Its
default process limit is ten minutes. Host-owned conversation history may remain
in the existing host profile; the runner deletes only its disposable project and
test/browser profiles, never credentials or unrelated conversations.

`Recovery` is deterministic E2E through the native window/composer, production
host adapter, actual stdio transport and a separate Rust app-server fixture. The
runner builds that peer as the `recovery-host` Cargo example; it is not packaged
with Forge. Each scenario uses its own project/database and durable peer counters.
Double Enter, reconnect and explicit retry are checked against the receiving
process's attempted/accepted request counts and actual partial files. It covers:

- Connection lost before acceptance, or after acceptance without a reply.
- Transport loss during streaming and a host-reported network stream failure.
- Stop before a turn ID, before send acknowledgement, and during an active turn.
- Definite rejection, a dropped history read, and cancellation during connection.

The checks preserve the existing delivery/file, draft, image and partial response;
resume the same conversation; distinguish an older identical message from the
new submission; and verify that only an explicit retry sends an unaccepted request.
The peer is the controlled failure boundary, not the cloud model. These tests do
not disable the machine's network, exercise a real provider outage, or establish
exactly-once execution inside the provider. They need a native Windows graphics
session, run without computer use/model usage, and belong in the ordinary local
regression command. Add a focused scenario here when fixing a reproducible
recovery bug instead of repeating manual disconnection tests.

The runner builds the test binary once using Cargo's configured target/cache,
executes each exact test in a separate process and fails on crashes, timeouts,
ignored or zero-test results. Default execution is locked/offline; `-Online`
allows Cargo to fetch missing dependencies. Each test has a 120-second limit
(`-TimeoutSeconds` overrides it); compilation has a separate 20-minute limit.

Fixtures and browser profiles stay in a disposable directory in the existing
target. Cleanup waits for the run's WebView2 processes to exit and removes the
fixtures. Failed deletion moves remaining files into root `lixo/desktop-tests`
and fails the command. The runner overwrites one `forge-ui-checks/latest.json`
report and `build.log` inside the configured target, recording exact tests,
durations, failures, test-binary hash and cleanup status. It does not operate the
installed app or use the user's project/host session. No new model turn is needed.

CI selects the six simulated UI areas and controlled ACP check. Run `Preview`/`Journey` locally when changing native
preview integration; hosted CI is not assumed to provide a usable graphics session.
These checks exercise source built as a test binary, not installation/update flows.

Automated checks are the default for repeatable UI behavior. Use computer use only
for a specific visual/OS integration question the automation does not answer or
an explicit human request, and state that gap. Do not repeat manual navigation for
every change. Playwright can target [WebView2 content](https://playwright.dev/docs/webview2);
it does not provide DOM locators for GPUI's native panels. Current preview checks
already inspect the real embedded browser from Rust, so no Node test stack or
remote-debugging port is needed for these scenarios.

## Product measurements

Measurements exist to show whether a change makes the product faster, lighter or
simpler, and what it costs. They are opt-in and excluded from CI:

```powershell
./scripts/measure-desktop.ps1
./scripts/test-desktop.ps1 -Area Performance,Streaming
```

`measure-desktop.ps1` uses the release binary (`-Build` refreshes it) with
throwaway profiles and no agent connection. It reports:

- product and test Rust lines;
- `unsafe` sites, and `unwrap`/`expect` calls outside test code. Workspace Clippy
  lints deny `unsafe` without a `// SAFETY:` comment and warn on `unwrap` outside tests;
- the packages Windows actually compiles, and the ones present in two versions;
- executable size;
- median time from process start to a native window handle (not first paint);
- app memory after a settle delay, and any WebView2 processes.

It writes `forge-measure/latest.json` in the target directory.

`Performance` runs a native hidden-window check in the unoptimized test binary:

- draws a 2,000-message history at the top, middle and tail;
- keeps typing while a 64 MiB reference imports;
- copies the timings into `forge-ui-checks/performance.json`.

`Streaming` builds that history through `protocol_event`, then streams a ~100 KB
markdown reply as 3,000 deltas in 60 ms batches (events, publish, one keystroke, draw),
following the tail and again from old history. It writes per-batch time, first→last 10%
growth, CPU, conversation renders and allocations to `forge-ui-checks/streaming.json`.
`FORGE_STREAM_SHAPE=paragraph|code|json` streams a reply with no blank line instead
(one paragraph, a fenced code block, minified JSON in a fence). For A/B, copy each
commit's optimized test binary aside and interleave runs.

`LongSession` compresses a working day: 300 agent turns (tool items, 0.3–12 KB streamed
replies, images) across three conversations with switches, sampling private memory, live
heap, keystroke and batch times every 25 turns into `forge-ui-checks/longsession.json`.
For budget numbers run it optimized (`cargo test --release`, see the test's name in the script).

`ReturnToApp` streams a reply through the production channel and 60 ms poll while the window
is behind other windows or minimized (6 interleaved runs each, `FORGE_RETURN_RUNS`,
`FORGE_RETURN_SECONDS`), then restores it with `SW_SHOWNOACTIVATE` and a posted `WM_ACTIVATE`.
It records when the first frame after return rendered and finished presenting, whether it
held every event applied before return, and hidden CPU and frames. The window is an off-screen
tool window that is never activated, so it does not touch the desktop; it is not a real Alt+Tab
(no restore animation, and an off-screen window may present differently). Budget numbers: optimized.

`Startup` times the app's own startup path in a hidden window that is never shown or focused:
Store open and list (200 conversations), `Forge::new`, the last conversation's 2,000 messages
(long replies, images) parsed and applied as the host's `Ready` event does, and the first full
draw of its tail, against an empty profile (`FORGE_STARTUP_RUNS`, interleaved). Process start to
window (see `measure-desktop.ps1`) and the agent connection are not included.
`PreviewLatency` times an HTML deliverable from open to WebView2 content ready and from a file
save to the refreshed content, in a hidden window (`FORGE_PREVIEW_RUNS`; the first run also
creates the WebView2 environment). Run 0 checks that no WebView2 runs before any agent turn; then a turn
edits note.txt, `FORGE_PREVIEW_TURN_MS` later (default 300) records the WebView2 processes' memory and edits
index.html, `FORGE_PREVIEW_LEAD_MS` before the open (default 0). `FORGE_PREVIEW_TURN_END` ends the turn first,
records the frame that releases the warm browser, and fails unless its processes exit within 10 s. For cold first opens run `FORGE_PREVIEW_RUNS=1` per process. Both fail if their window becomes visible or takes focus.
Budget numbers: optimized.

Draw times are CPU dispatch, not GPU presentation.

Native tests size their hidden window with `resize_without_activating`, never
`Window::resize`: it activates the window, which can then take the foreground and the
maintainer's typing (extra characters in the streaming draft). `Streaming` fails if
its window becomes active.

Compare against the previous report before and after a change. Concurrent
builds skew timings, so rerun on a quiet machine before trusting a difference.
Line count is a warning signal, not a target: growth needs a reason.

## Maintenance and delivery

Keep only current documentation, assets and useful tests in working folders.
Remove superseded implementations and their dedicated consumers together. Do not
retain old source, screenshots, installers or alternate artwork as a precaution.
Preserve user projects, credentials, active build caches and dependencies still
used by the product. If an authorized deletion fails, isolate the remainder in
`lixo` at the repository root and report it; a move does not free disk space.

Report changes, actual verification and limitations. A render is not evidence of
an installed journey, and an installed journey is not independent human acceptance.
Do not commit, push or publish unless requested. Preserve human authorship.
