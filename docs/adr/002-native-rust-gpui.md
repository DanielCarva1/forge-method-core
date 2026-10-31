# ADR 002 Native Rust interface with GPUI

Status: accepted direction. Recorded 2026-10-26. GPUI was part of the accepted
2026-10-17 implementation; the maintainer reaffirmed the Rust UI requirement.

## Context

Forge needs a coherent native application with the same implementation language
for state and presentation. Maintaining a separate Tauri/HTML/CSS/JavaScript UI
would preserve a second frontend and conflicting design instructions.

## Decision

Use Rust for `forge-core` and `forge-desktop`, with GPUI Kit for the application
interface. Use its existing controls, themes and icons rather than building a
parallel component framework. Wry/WebView2 is limited to previewing HTML artifacts
within the native result pane. It is not an alternative application frontend.

Upstream GPUI and community Rust components may be used together when their
versions and GPUI types are compatible. The maintainer explicitly allows both;
this decision does not restrict development to one distribution's assets or
controls. Check the dependency graph before adding a component, reuse existing
capabilities and avoid redundant UI libraries or a second frontend stack.

The current visual direction is Obsidiana, Pintura and Maré with a shared layout:
collapsible chats on the left, conversation left/center and result on the right.
Native panes support moving, resizing, maximizing, minimizing and restoring.
Each major pane also owns an independent GPUI view and update boundary, as
specified in [ADR 004](004-independent-gpui-views.md); floating geometry alone
does not satisfy this requirement.
Light/dark/system, opacity and contrast are separate preferences. Two local
material textures complement real native controls; screenshots are not UI assets.

The [design system](../../apps/desktop/design/design-system.md) owns presentation
rules. Its Rust source owns exact token values. Old artwork, CSS and visual
experiments are not fallback implementations or alternative authorities.

## Consequences

Product UI changes are implemented and verified in GPUI. Generated concepts alone
cannot establish usability or fidelity. WebView2 remains a Windows prerequisite
for HTML previews. The app has no Node build, but still depends on external host
and platform components; Rust source does not imply a dependency-free executable.

On Windows, select GPUI's HWND swap-chain renderer at process startup. The current
GPUI DirectComposition target is above native child windows and hides WebView2.
Construct the browser asynchronously outside GPUI render/update borrows: the
synchronous WebView2 builder pumps messages and can reenter GPUI. Verification
must include visible pixels and interaction in the installed app; a loaded DOM
alone does not establish a usable preview.
