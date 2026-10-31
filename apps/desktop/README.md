# Forge Desktop

Native Rust/GPUI Kit application in the root Cargo workspace. Run
`cargo run -p forge-desktop`. Wry/WebView2 renders HTML deliverables within the
result pane. Codex owns model execution, tools, credentials and conversation history.

## Build and package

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

Run `./scripts/test-desktop.ps1` in PowerShell 7 for six focused checks, or select
`-Area Layout`, `Independent`, `Conversation`, `Preview`, `Journey` or `Recovery`.
`-Area LiveJourney` explicitly enables real model turns and is excluded from normal
regression checks and CI. See [contributing](../../CONTRIBUTING.md#desktop-ui-automation)
for requirements, isolation, timeouts and the single current report.
Routine regression verification requires no computer use.

## Current checkpoint — 2026-10-30

Authorized scope: update the installed app with the recovery corrections, validate
that executable, and commit/push the current native implementation to the existing
GitHub repository. Naming discussion is open; no product/repository rename yet.
No delegated worker or real model turn was used.

The minimal Rust core, four independent GPUI views and transactional submission
reconciliation are implemented. Recovery keeps an uncertain-send marker and an
optional history boundary; only validated inactive-thread history can resolve it.
New drafts/references survive reconciliation, and Stop works while the host's
send acknowledgement is outstanding. Unknown effects are never auto-replayed.

Current 0.2.0 production build, package and installed executable match SHA256
`93C22CDCB1CD3B531500420481B12B1C24C41A4292A8A404701ACA80D82C66BF`.
Installed executable: `D:/UserApps/User/ForgeNative/bin/forge-desktop.exe`.
Sole package: `D:/forge-method-core-build-cache/current-package`; its NSIS installer
was regenerated (SHA256
`57E68778BF603805542A28C5A0B2F837A66E3424E705367FBB990B88CDCE4D83`).
User data remains `D:/UserApps/User/ForgeNative/data`; host profile
`D:/CodexData/.codex`. Validation used separate disposable data/project folders.

Actual verification in this slice:

- Release compilation and `cargo fmt --all -- --check` passed.
- `-Area Recovery,Conversation` passed: one exact test each, 18.71s and 2.19s.
  Recovery exercised all ten controlled native fault scenarios.
- The actual installed executable passed three additional controlled-host cases:
  lost send acknowledgement followed by forced Forge termination and fresh-process
  recovery (one attempt/acceptance); loss before acceptance, reconnect preserving
  draft/image, then one explicit retry (two attempts, one acceptance); and Stop
  while send acknowledgement was outstanding (one attempt/acceptance/interrupt).
  SQLite checks preserved work/delivery and original/partial files. The installed
  UI showed recovered image/history and the correct composer state.
- Current evidence: `D:/forge-method-core-build-cache/main-target/forge-ui-checks/latest.json`,
  including `installedAcceptance`. Disposable profiles were removed; no screenshots
  or alternate packages were retained.

Installed inspection used computer use for the specific package/runtime gap.
The maintainer objected to foreground interruptions. Continue ordinary work and
repeatable verification through terminal/native automation; do not bring the app
to the foreground for routine checks.

Remaining: real provider auth/quota/outage recovery; forced termination during
real-provider execution and OS failure; clean-machine login/install/update/uninstall;
DPI/accessibility/performance; independent human acceptance. See [READINESS](READINESS.md).
The next smallest acceptance slice is first use on a clean profile/machine.
No worker/build/model turn remains active. Usage/cost attribution is unavailable.
