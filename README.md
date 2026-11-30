# Forge

Forge helps people create through conversation. The person and agent agree on
an outcome and what done means. The agent guides decisions, explains relevant
tradeoffs and chooses how to execute. Forge keeps the agreement, continuity and
inspectable result available to the person.

## Download (Windows)

Get `Forge-Setup.exe` from the [latest release](https://github.com/DanielCarva1/forge-method-core/releases/latest)
and run it. Forge is free; bring your own agent: Codex with a ChatGPT account,
Claude through Claude Agent ACP, or an API key (Anthropic, OpenRouter, DeepSeek
or Kimi) through OpenCode. The interface is in English or Brazilian Portuguese.
The installer is not signed yet, so Windows SmartScreen may ask you to choose
**More info → Run anyway**.

## Implementation

The workspace contains two Rust packages:

- `forge-core`: SQLite work records, revisions, deliveries and session continuity.
- `forge-desktop`: native GPUI interface, Codex and ACP agent connections, and
  API-provider configuration through OpenCode.

GPUI renders the application. Wry/WebView2 renders HTML deliverables inside the
result pane.
The agent chooses its method; Forge does not impose phases or model-specific rules.

## Windows development

Requires Rust, MSVC build tools, a working GPU, WebView2 for HTML previews and an
installed execution host (Codex, Claude Agent ACP or OpenCode).
Run `cargo run -p forge-desktop`. API connections require OpenCode plus a provider
key/model, configured in the conversation's connection settings. See [contributing](CONTRIBUTING.md)
for focused verification and [desktop](apps/desktop/README.md) for packaging,
profiles and the current candidate. An old installation receipt is not evidence
that the executable is still installed.

## Documentation

- [Context and vocabulary](CONTEXT.md)
- [Architecture](docs/architecture.md) and [decisions](docs/adr/README.md)
- [Development plan](docs/development-plan.md)
- [Design system](apps/desktop/design/design-system.md)
- [Acceptance criteria](apps/desktop/READINESS.md)
- [Security](SECURITY.md) and [license](LICENSE)
