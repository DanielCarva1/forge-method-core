# Agent work and continuity

Current agreement, consolidated 2026-10-26. These are development instructions,
not a Forge runtime workflow. The maintainer's current instructions take priority.

## Ownership and scope

Understand the goal, context, owner and impact before editing. Prefer direct,
scoped work. Delegate when the maintainer requests delegation; the parent retains
integration and verification. If delegated, give each worker a bounded outcome,
owned files, acceptance checks and stop conditions. Preserve others' changes.
The human should not have to switch models, manage workers or open extra chats.

Do not commit, push, create branches or publish without a request. Actual host
permissions remain authoritative. A worker's success report is not independent
verification of its changes.

## Focused verification

For a Rust change, check the affected package and target, then run the relevant
named test/module once. Confirm that tests actually ran. Repair failures and repeat
only the affected check; broaden only for a concrete risk introduced by the change.
Full workspace or unfiltered crate test suites require explicit human instruction.
Keep Clippy scoped as well. Documentation-only edits need reference/content checks.

Reuse the existing Cargo target/cache. Do not create a cache for each task or move
builds to another drive. Release builds are delivery steps, not routine checks.
Compilation, native rendering, host integration and human acceptance are different
evidence. Report what was actually checked and what remains uncertain.

Routine desktop UI verification uses `scripts/test-desktop.ps1 -Area <area>`;
see CONTRIBUTING for the focused areas and explicit real-host journey. Prefer this automation over repeated
computer-use navigation. Use computer use only to answer a stated visual/OS gap
not covered by the tests or when the maintainer explicitly requests it. Do not
claim that the test binary verifies an installed package or every visual detail.

## Current documentation and recovery

At start/resumption and after context reset, read root AGENTS.md, this agreement,
the desktop README checkpoint, git status and the relevant context/ADRs. Do not
reconstruct decisions from an old release note or a process ID in a prior chat.
The plan owns remaining work; the checkpoint owns the immediate next step.

Replace the checkpoint with current state after a completed slice: accepted scope,
changes, actual verification, remaining blockers, active workers if any and next
smallest step. Do not append a permanent diary of attempts. Keep one current
candidate and current assets; remove superseded development outputs when authorized.
User projects, credential stores and product agreement/history data are separate
from development screenshots, logs, old source backups and installers.

## Honest reporting

Report observed usage only when attributable telemetry exists. Distinguish token
usage, API-equivalent estimates and subscription allowance; never infer one from
another or double-count cumulative snapshots. Do not invent savings, model identity
or a counterfactual benchmark. When usage/cost is unavailable, say so briefly.
