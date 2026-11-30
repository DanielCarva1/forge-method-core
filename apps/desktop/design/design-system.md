# Forge native design system

Current direction, consolidated 2026-10-26. Obsidiana, Pintura and Maré share one
native GPUI layout. The visual direction was accepted on 2026-10-18; subsequent
work still needs actual UI verification appropriate to each change.

## Layout and interaction

Chats expand on the far left and collapse to an icon rail. Conversation occupies
the left/center; the actual result appears on the right. Secondary agreement and
navigation content recede when not needed. Pane focus must not cause surprising
movement or lose a draft.

The workspace follows the full window size, including ultrawide and maximized
windows. Keep a small outer margin; do not cap the whole application as a centered
card. Result uses one header for its filename and actions. A separate file selector
is only needed for multiple deliverables or returning from another selected file.
The preview starts directly below that header.

Show newly created HTML/image artifacts before the agent finishes its turn, then
refresh the selected artifact as saved files change. Batch rapid file writes rather
than reloading on every rendered frame. Do not replace a person's selected preview
with every new intermediate file. The document's own layout is distinct from the
native Forge controls around it.

Panes move, resize, maximize, minimize, reopen and organize. Maximizing one hides
the others temporarily and restoring recovers the layout. Errors and pending
human decisions retain a visible attention cue when conversation is collapsed.
The composer groups text, attachments and send; interruption appears while running.
Model selection opens a dropdown with the current choice marked, direct selection,
keyboard navigation and bounded scrolling. Opening the list never changes the
model. Long model names truncate while keeping Send within the smallest pane.
The result pane keeps its preview visible beneath a compact activity strip.
Show observable agent actions and the latest detected file change; details expand
into a bounded list. Waiting for the person, interruption and disconnection must
remain explicit. Do not invent percentages or equate a finished turn with a
validated result. Unknown activity falls back to a plain working state.

Conversation, Result, Conversations and Agreement are all movable internal windows.
Drag their title bars; all four edges and four corners resize in both directions.
Keep the same behavior for HTML and native content. The browser must leave these
hit areas accessible and respect rounded outlines, including occluding windows.
Save geometry when the pointer is released, even above another window. A visible
`Restaurar layout` button returns geometry/visibility to the default arrangement
without changing drafts, work records, artifacts or appearance preferences.

Each of the four areas is a persistent GPUI view with its own presentation state
and notifications. Conversation streaming, artifact refresh, navigation and the
agreement can update together. An unrelated update must preserve another area's
draft, scroll and controls and must not rebuild its contents unnecessarily.
Theme/geometry and shared work changes may intentionally affect multiple areas.
Movability and independent updating require separate verification.

## Themes and tokens

| Theme | Appearance | Material |
| --- | --- | --- |
| Obsidiana | Charcoal, warm copper accents, mineral glass | `materials/obsidian-glass.png` |
| Pintura | Paper reading surfaces, ink/teal workspace, serif headings | `materials/mare-glass.png` |
| Maré | Deep teal, pale warm accents, translucent surfaces | `materials/mare-glass.png` |

Light/dark/system, opaque surfaces and high contrast are independent preferences. Theme changes preserve geometry and data.
`../src/appearance.rs` owns exact semantic colors, typography and control tokens;
do not duplicate hex tables in documentation. Windows body text is Segoe UI,
Pintura headings use Georgia, and the base type size is 18 px with bounded
viewport scaling. Native GPUI Kit controls and Lucide/vector icons stay interactive.

## Interface language

Explain the purpose of each area and the next useful action in short, concrete,
plain language for non-developers (natural US English and Brazilian Portuguese).
The interface is bilingual: every visible string is written once at its call site
with `tr!("English", "Português")` or `tf!(...)` for formatted text, English first.
Never add a user-visible literal without both languages; text sent to the agent
stays English-only. Empty result panes explain that the creation preview will appear there;
the conversation invites the person to describe their intended result. Loading,
connection and error labels describe the actual state. Do not use motivational
slogans, poetic metaphors or narrative filler in place of an explanation.
This applies to onboarding, empty states, tooltips and installed help text.

## Materials and states

Use the two listed textures with native gradients, translucency, borders and
shadows. These are material fields, not baked interface screenshots or live OS
backdrop blur. Paper reading surfaces remain distinct from glass chrome.
User imagery belongs to content and attachments, not automatic topical wallpaper.

Verify empty, populated, loading, error and human-decision states. Text, focus,
contrast and scroll controls must remain usable at supported viewport sizes and
DPI. Native render tests establish pixels under their test conditions; installed
journeys and independent human acceptance remain distinct checks.

Changes to visual direction require an explicit product decision and removal of
superseded assets and consumers in the same change.
