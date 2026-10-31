# ADR 001 Outcome and continuity as the core

Status: accepted direction. Recorded 2026-10-26. The minimal-core change was
accepted on 2026-10-17 and reaffirmed in the current product discussion.

## Context

Prescribing an agent's reasoning, phases and evaluation machinery ties Forge to
limitations of a particular model generation. The product is intended to elevate
human capability when creating things and to benefit from better models.

## Decision

The core retains the intended outcome, optional definition of done, revision,
status, delivery and session continuity. The agent chooses research, planning,
execution and verification. It guides the person in ordinary language, surfaces
relevant missing considerations and asks for decisions requiring human judgment.
A simple task needs no mandatory planning ceremony.

Forge does not contain a governance engine, phase graph, policy release, domain
pack, evaluator registry or workflow selected by model name. Guidance is based on
the actual goal and context. Deliveries state observations and limitations; a
completed model turn is not proof that the goal was achieved.

## Consequences

A model upgrade can change strategy without rewriting a Forge method. Protocol
compatibility and ordinary product maintenance remain necessary. Semantic quality
must be assessed through actual artifacts, tools and human judgment; the core
checks record consistency, not whether every claim is true.

Implementation: `crates/forge-core/src/lib.rs` and the `forge_work` integration in
`apps/desktop/src/host.rs`. Scope and terms: [CONTEXT](../../CONTEXT.md).
