---
name: Vespera Design Review
description: Evidence-first Slint UI critique and polish for Vespera. Use for "make it feel less generic", hierarchy/density/alignment/typography/contrast complaints, visual polish, empty/error states, or any layout change in ui/; judges against docs/DESIGN.md and ui/theme.slint, not web trends.
---

# Vespera Design Review

Vespera is a dense desktop settings app with a Noctalia v5-inspired grammar, not a web dashboard. A change is done when it reads as one deliberate system, not when it merely compiles. This is a critique-first workflow: gather visual evidence, reconstruct the local design system, rank real problems, then fix only with tokens and existing components.

## 1. Read the design truth before judging

Read:
- `docs/DESIGN.md` — principles, spacing, layout, type, color, motion.
- `ui/theme.slint` — the actual tokens and aliases.
- `ui/components.slint` — existing components and variants.
- The affected `ui/app.slint` surface and its journeys in `tests/ui_journeys.rs`.

List in your report the tokens/components the surface already uses. Never propose a value that is not a token.

## 2. Capture evidence, do not guess

- `cargo build`
- `SLINT_SCALE_FACTOR=1 cargo run --example screenshot -- --config <fixture> --section <id> --size 920x600 --out /tmp/opencode/<name>-920.png`
- Repeat with the same `SLINT_SCALE_FACTOR=1` at `--size 1180x780`, and add one taller `1180x1100` capture when the page scrolls (the Config files card and complete Updates card can sit below the fold).
- On a tiling compositor `set_size` is clamped; for exact sizes use a private headless Umbriel: `WLR_BACKENDS=headless`, `WLR_HEADLESS_OUTPUTS=1`, `WLR_LIBINPUT_NO_DEVICES=1`, keep `XDG_RUNTIME_DIR`, wait for the Wayland socket, create an output at the target size, then destroy the default headless output. `SLINT_SCALE_FACTOR=1` alone does not force the size.
- `--config <path>` makes the root explicit/read-only and hides the discovery overlay. For the normal user state, put the fixture under a temporary `HOME`/`XDG_CONFIG_HOME/umbriel/` (or omit `--config`); capture the explicit/read-only state separately.
- The example exposes only `--config`, `--umbriel`, `--section`, `--advanced`, `--size`, `--out`; it seeds the Updates initial lines but cannot seed pending/dirty, banners, dismissed discovery, or a scrolled inventory. Render what it can and use journeys for interaction states; do not claim an unrendered state.
- Page-triggered overlays (for example the discovery prompt for unloaded rule files) are part of the screen; inspect them, not only the section body.
- A temporary `HOME` without a session DBus has no gsettings, so the capture may use the fallback `Sans`; do not judge the real system font from that capture.
- Open the PNGs and inspect them; do not judge from code alone.
- Use journeys for focus order, tab order, clipping, and geometry when pixels are not enough.
- If a state cannot be rendered, say so; do not invent a visual finding.

## 3. Reconstruct the local system

For the surface, list:
- Reading order: page title/subtitle → group panels → rows (label, value, description) → actions.
- The one primary action and the secondary/destructive actions.
- Spacing rhythm and row heights from tokens.
- Type scale/weights and where mono is allowed.
- Color roles for surface, on-surface, primary, error, focus, hover, selected.
- States: default, hover, focus, disabled/read-only, dirty/pending, empty/loading/error.
- What is unique to this page; keep it.

## 4. Vespera checklist

### Hierarchy
- One primary action per surface; no competing accent fills.
- Page title and subtitle explain the surface; group titles are scannable.
- Labels are sentence case; values are the strongest thing in a row; descriptions are optional and quieter.
- Empty states explain the next action and offer it, not decoration.

### Density and rhythm
- Only the documented spacing steps (2/4/8/12/16/24/32); no 6/10/14/18/20/22.
- Containers own padding: cards 12, page 24, panels 16; list gaps 4, control gaps 8, panel gaps 12.
- Row heights stay consistent within a list; no nested cards; one `radius-xl` panel per group.
- Dense is not cramped: actions and labels never touch.

### Alignment and layout
- Label/value/action columns line up across rows; trailing actions form one cluster.
- Sidebar 248, reading column capped at 1100 and centered; no full-bleed cards.
- At 920×600 nothing clips or overlaps; the page scrolls instead of squeezing.
- Tab order follows reading order; focus is never lost after a dialog closes.

### Typography
- System UI font via `Theme.font-family`; mono only for paths, TOML, code, shortcuts.
- Use the documented 400/600/700 weights and the type scale; no literal families/sizes; do not invent weights.
- Section titles 600, group headers 700, body regular; no all-caps noise.
- Elide only where the full value is available elsewhere; no truncated primary actions.

### Color and contrast
- Role tokens only, except the documented raw-syntax hues; no gradients, glows, or decorative translucent layers.
- Hover, selected, focus, disabled, and error are distinct; error is never decoration.
- Body text meets 4.5:1 in the dark fallback and the user-derived light palette; focus rings remain visible on filled buttons.
- The palette belongs to the user; never hardcode a skin.

### Affordances
- Focus ring on every interactive element; icon-only buttons have accessible names.
- Disabled and read-only look different and behave differently.
- Destructive actions are separated and labeled; no surprise immediate writes.
- Loading/empty/error states say what happened and what to do.

### Motion
- Only the documented group fold animates layout (160 ms); hover/toggle feedback is 120 ms; nothing else shifts layout.
- No entrance animation, bounce, parallax, or decorative motion.
- Motion never blocks input or shifts layout.

### Copy
- Short, direct, sentence case; no marketing voice.
- One term per concept (keybind, rule, pending, restart).
- Errors: what happened + what to do; no raw paths without a next step.

### Generic tells to remove
- Identical stacked cards, a rounded icon tile above every heading, centered hero/empty states.
- Purple/blue AI gradients, glassmorphism, excessive borders, inconsistent radii.
- One-off components that duplicate an existing variant.
- Decorative icons that carry no meaning; fake "stats" or filler content.
- Everything the same weight/size, so nothing leads.

### Accessibility
- Visible focus, keyboard reachability, tab order, labels/roles, target sizes.
- Contrast for text and focus; no color-only state.
- Screen-reader names for icon-only controls and status changes.

## 5. Report before fixing

When asked to review, do not edit yet. Return:

| # | Severity | Location | Evidence | Problem | Proposed change |
| --- | --- | --- | --- | --- | --- |

Severity: P0 blocking (clipping/overlap/a11y/usability), P1 hierarchy/density, P2 polish, P3 nice-to-have.
Evidence: screenshot path/state/size, journey name, or measured geometry.
Proposed change: token/component names, not "make it nicer".

Then:
- **Improve first** — the single highest-leverage change and why.
- **Verify** — renders inspected (section, sizes, states), commands run, tests.

No evidence, no finding. If the surface is already coherent, say so and list only P2/P3.

## 6. Fix rules

- Tokens only; no literals. Reuse `ui/components.slint`; add a variant before adding a one-off.
- Keep behavior/state in `src/app.rs`; report the exact property/callback contract if the UI needs one.
- Never add Noctalia/Umbriel logos, wordmarks, icons, or branded screenshots; icons stay original Vespera artwork.
- Report doc/token changes to `@vespera-docs` and journey changes to `@vespera-tester`; `@vespera-ux` writes only `ui/**`, with any tool.
- Re-render the affected states at 920×600 and 1180×780 after the change and compare before/after.
- A green suite is not visual proof; journeys assert geometry and accessibility, not pixels.

## 7. Guardrails

- Review read-only unless the task asks for implementation.
- Do not flatten Vespera into a generic web dashboard; the target is a compact desktop settings surface in the Noctalia v5 grammar.
- Do not invent new tokens for one screen; propose a systemic change or fix the screen with existing tokens.
- Do not copy third-party design-skill text or assets; this skill is Vespera's own.
- Do not write critique reports into the repo unless asked; keep them in the response.
