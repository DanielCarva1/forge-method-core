# ADR 004 Independent GPUI views within one workspace

Status: accepted and implemented. Recorded 2026-10-26 following the maintainer's
explicit request for independently updating internal windows.

## Context

Movable rectangles do not establish independent view state or rendering. Building
Conversation, Result, Conversations and Agreement in one `Forge::render` made
unrelated presentation work follow changes to the application controller.

## Decision

Each of those four areas is a persistent GPUI `Entity` implementing `Render`.
`Conversation` owns its presentation model, question inputs and list view state;
`Creations` owns its list/selection model; `Agreement` owns its work presentation;
`ResultPane` owns artifact selection, asynchronous loads, file watcher, browser
creation and refresh lifetime. Element identities retain local scroll state.

`Forge` remains the application/session controller and workspace: one host
connection, shared work records, commands, geometry, stacking and appearance.
It publishes typed projections only when the data used by a view changes. Views
render their own models and send user actions through a weak controller handle;
they do not borrow the controller to construct their contents. A work selection
or theme change intentionally affects multiple views. Durable work/session data
has one owner in SQLite; presentation models are not new databases or transcripts.

Compose the four views with GPUI's cached-view support. Notify the changed view;
reuse unaffected siblings' layout/paint when geometry, theme and dependencies
permit. Result watches files independently of host polling.
Loading and decoding run outside the UI thread; UI changes return through the owning entity's context.
Stale load completions cannot replace a newer preview selection.

Internal windows share GPUI's UI thread and final frame composition. They are not
independent OS windows or one thread/GPU renderer per pane. HTML artifact contents
remain in WebView2, with native clipping coordinated by the workspace. No second
frontend, rendering framework or execution scheduler is introduced.

## Verification and consequences

Tests must observe actual `Render` invocations, not just field changes or draggable
borders. The focused four-pane test keeps every view visible, changes each one in
isolation without rendering siblings, then interleaves twelve rounds of stream,
preview, creation-list and agreement updates while preserving the draft. The
native preview test also changes conversation/agreement while HTML refreshes.

Geometry, keyboard and native-child-window tests remain separate regression checks.
These checks do not establish a frame-rate guarantee, arbitrary multiple preview
instances, separate simultaneous host sessions, all DPI configurations or acceptance
by an independent user. Future views must follow the same ownership boundary.
