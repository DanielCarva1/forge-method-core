# Forge Desktop

Native Rust/GPUI Kit application in the root Cargo workspace. Run
`cargo run -p forge-desktop`. Wry/WebView2 renders HTML deliverables within the
result pane. Installed agents own execution, tools, permissions and history.
Codex uses app-server; Claude Agent ACP and OpenCode use ACP v1. API connections
through OpenCode support Anthropic, OpenRouter, DeepSeek and Moonshot/Kimi.

## Build and package

Needs current stable Rust: GPUI 0.12 fails on 1.97, and 1.100 is tested.
Use the existing target directory reported by Cargo metadata. On this machine it
is `D:/forge-method-core-build-cache/main-target`; no per-task cache is needed.
See [contributing](../../CONTRIBUTING.md) for focused checks.

`scripts/package-windows.ps1 -Install` builds/packages and installs locally,
reusing the registered installation directory. `-InstallDirectory <path>` overrides
that directory. For the packaged app, run `Forge-Setup.exe`; its directory page
also remembers the installed location.
Pass `-Nsis <path-to-makensis.exe>` for the user-facing Windows installer.
Use `-SkipBuild` only when the existing release binary matches the intended source.
Package creation, installation and external publication are distinct actions.

Data defaults to `%LOCALAPPDATA%/ForgeNative/forge.sqlite3`. `FORGE_DATA_DIR` selects
the data directory; `FORGE_CODEX_EXE` selects a host executable. Keep user projects
and credentials outside development cleanup. Launcher-specific LocalAppData
redirection must be checked before assuming a particular profile is in use.

## Automated UI checks

Run `./scripts/test-desktop.ps1` in PowerShell 7 for ten focused checks, or select
`-Area Layout`, `Independent`, `Conversation`, `Models`, `Activity`, `Connection`, `Providers`, `Preview`,
`Journey` or `Recovery`.
`-Area LiveJourney` explicitly enables real model turns and is excluded from normal
regression checks and CI. See [contributing](../../CONTRIBUTING.md#desktop-ui-automation)
for requirements, isolation, timeouts and the single current report.
Routine regression verification requires no computer use.

## Current checkpoint — 2026-11-30

Scope: English interface for an American audience, keeping Brazilian Portuguese.
`src/i18n.rs` holds `tr!`/`tf!` (English first). The language comes from
`FORGE_LANG`, then the Windows UI language (English unless Portuguese), and can be
changed under Appearance → Language (saved as `language` in preferences.json).
Text sent to agents stays English; agents answer in the person's language. The
installer auto-selects English or Portuguese; `README.html` (English) ships next to
`LEIA-ME.html`. API connections now pass OpenCode `permission` rules: project
edits proceed; shell commands and outside paths ask in Forge (validated with
OpenCode 1.14.33 `debug config`; Providers check passed). Version 0.3.0.

Verification actually run: desktop check, Clippy `-D warnings`, fmt, lib tests
(20 passed), and `test-desktop.ps1` areas Layout, Conversation, Connection,
Providers, Activity, Models, Independent, Recovery, Preview, Journey (all pass;
UI tests run in English via `FORGE_LANG=en`). The Layout test fixture now keeps
its project under `Projects/`, as production does; it previously reported the
saved `preferences.json` as a project change. The NSIS script compiles with `/WX`.
The packaged executable launched with a temporary profile in English and stayed
running (window title Forge). No visual inspection, model turn or installer run.

Follow-up 0.3.1: light-mode glass panes used a dark tint and looked murky (the
default for light-mode Windows); they now use pale tints. "Reset layout" keeps
contrast in Painting dark. First-use copy names Codex, Claude and API keys.
Checked by window captures of the installed 0.3.1 and the release build in all
light/dark variants (temporary profiles), all ten UI areas, and LiveJourney with
the real signed-in Codex: first run failed once on a 30s reconnect timeout
(graceful notice, nothing resent), second run passed (101s).

Delivery: package at `D:/forge-method-core-build-cache/current-package`.
Installer SHA256 `E1D5D2CFE06EE7B3CE33B4D3831C959DBEFBDBACA4B08D6ED929080522BD12BD`.
0.3.1 is installed at `D:/UserApps/User/ForgeNative/bin`. Release
`desktop-v0.3.1` (latest) holds this installer; the public download matched its SHA256.

Limits: an installed agent (Codex, Claude Agent ACP or OpenCode) is still required
to use Forge. See READINESS and the development plan for acceptance limits.
