# Forge context

Forge elevates people's ability to create with AI. Through ordinary conversation,
the person and agent establish the intended outcome and what done means. The
agent explains decisions, helps identify missing considerations relevant to that
outcome, and chooses research, implementation and verification methods.

Forge provides a native interface, durable agreement/result records and access
to the host's conversation and tools. Guidance is contextual: noticing a missing
step does not create a universal checklist or mandatory lifecycle.

## Vocabulary

- Work: intended outcome, optional done-when criteria, status and delivery.
- Revision: optimistic concurrency counter for a changed work record. Earlier
  agreements remain readable; changing the agreement invalidates an older delivery.
- Delivery: summary, actual observations, limitations and artifact references.
  It records reported evidence, not an independent guarantee.
- Session: a host conversation reference, local draft, message attachments and
  uncertain-send marker.
- Host: owns model execution, tools, conversation history and actual permissions.
- Attachment: ordinary reference material supplied for the work.

## Boundaries

The workspace has `crates/forge-core` and `apps/desktop`, both written in Rust.
GPUI Kit renders the interface; SQLite owns transactions and recovery. The host
owns execution. There is no second scheduler, sandbox, transcript database or WAL.

No mandatory method, phase graph, evaluator registry, domain pack, per-tool
receipt or model-specific workflow belongs in the core. A model upgrade can
improve strategy without a methodological rewrite. Protocol and library changes
still require ordinary compatibility maintenance.

The human decides outcomes and material tradeoffs. Actual host permission
requests remain explicit. A completed turn does not by itself prove delivery.
See [architecture](docs/architecture.md) and [ADRs](docs/adr/README.md).

## Provider direction

Clarified by the maintainer on 2026-10-31: Forge must support models beyond GPT,
including Claude, OpenRouter, DeepSeek and Kimi. Codex is the currently implemented
execution host, not a product requirement that all models come from OpenAI.
Providers supply models; an execution host also supplies tools, permissions and
conversation continuity. Both installed agents and APIs with keys are required.
Codex retains its concrete adapter. ACP v1 connects Claude Agent ACP and OpenCode;
OpenCode executes API-backed work with Anthropic, OpenRouter, DeepSeek or Moonshot
(Kimi). These agents must be installed separately. Forge configures the selected
connection and stores API keys in the Windows credential vault. Provider details
remain outside the durable core; sessions retain only their host identity.
Controlled protocol checks and initialization do not establish live model quality
or complete compatibility with every provider/model version.
