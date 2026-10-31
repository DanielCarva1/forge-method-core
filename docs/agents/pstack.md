# Use pstack for a scoped Forge task

Invoke pstack explicitly in Codex when a task benefits from its playbooks.
Keep ordinary work under [AGENTS.md](../../AGENTS.md) and the
[orchestration agreement](orchestration.md). No permanent global mode is required.

## Choose a goal and a finish condition

Read [Forge context](../../CONTEXT.md) before naming domain concepts.
The current workspace has two packages, `crates/forge-core` and `apps/desktop`.
Use the [development plan](../development-plan.md) for accepted scope.
For desktop tasks, read the latest [session checkpoint](../../apps/desktop/README.md).

For help without starting implementation, send this message in Codex:

```text
$pstack-plugin:poteto-help How should I scope a change across crates/forge-core and apps/desktop while preserving Forge's focused-check policy?
```

For a bounded investigation, send this message:

```text
$pstack-plugin:poteto-mode Inspect how crates/forge-core and apps/desktop preserve a draft across restart. Finish with source citations and one proposed focused check. Do not edit files, run Rust builds, or call a paid external provider.
```

For implementation, state the accepted behavior, owned paths, and an observable
finish condition. Explicit invocation does not authorize commits, pushes, issues,
pull requests, releases, or other external publication.

## Read the local configuration

Resolve Codex files in PowerShell without changing `CODEX_HOME`:

```powershell
$pstackCodexRoot = if ($env:CODEX_HOME) { $env:CODEX_HOME } else { Join-Path $env:USERPROFILE '.codex' }
Get-Content -Raw (Join-Path $pstackCodexRoot 'pstack/README.md')
Get-Content -Raw (Join-Path $pstackCodexRoot 'pstack/models.md')
```

The installed pstack roles initially inherit the parent model and reasoning effort.
Apply the project's routing policy before any dispatch. The parent owns routing,
integration, verification, and usage reporting. Change routing through
`$pstack-plugin:setup-pstack` only when requested. Keep native review panels labeled
single-family. Different personas do not establish model-family diversity.
Configure external provider seats only with explicit authorization for their use.

Use the `pstack-plugin:` names returned by native skill discovery.
If a custom role is unavailable in the current chat, use an available agent type.
Resolve its intended role file under `agents` in the Codex directory above.
For a delegate, read `agents/poteto-agent.toml` and pass its `developer_instructions`
explicitly, together with the absolute installed `poteto-mode/SKILL.md` path.
Read that skill and its `references/windows.md` before execution.
For other roles, use their corresponding role file and preserve its restrictions.
Report the fallback rather than claiming that the custom role loaded.
No-write instructions do not establish a separate filesystem sandbox.

## Verify only the affected behavior

Follow the [focused Rust feedback loop](orchestration.md).
Scope checks to `forge-core` or `forge-desktop` and the affected target.
Use a module or test filter, and confirm that relevant tests actually ran.
Full workspace and unfiltered crate test suites require an explicit human request.
Documentation-only changes need link and content checks, not Rust compilation.
Report actual checks, limitations, and unavailable usage evidence.
