# Vespera design language

Status: v1, 2026-11-30. Source of truth for spacing, sizing, typography, color, and motion.
Tokens live in `ui/theme.slint`; fix doc and tokens together. Vocabulary follows Noctalia v5
(MIT) without its assets or branding.

## Principles

1. **One rhythm.** Every gap, padding, radius, font size, and height is a token.
2. **Dense, not cramped.** 8 px between controls, 12 px in cards; no 6/10 px padding.
3. **Hierarchy by contrast.** Prefer a surface step, weight, or opacity to borders.
4. **Grouped panels, flat rows.** One `radius-xl` panel per group; compact rows keep cards.
5. **The palette belongs to the user.** Map colors to roles; the seven raw syntax hues are
   the documented exception.
6. **Motion is feedback.** 120 ms hover/toggle, 160 ms group fold; no entrance animation.

## Foundations

### Spacing

Only these steps; no 6, 10, 14, 18, 20, or 22 px.

| Token | Value | | Token | Value |
| --- | --- | --- | --- | --- |
| `space-2xs` | 2 px | | `space-lg` | 16 px |
| `space-xs` | 4 px | | `space-xl` | 24 px |
| `space-sm` | 8 px | | `space-2xl` | 32 px |
| `space-md` | 12 px | | | |

| Alias | Value | | Alias | Value |
| --- | --- | --- | --- | --- |
| `gap-stack` | 2 px | | `card-padding` | 12 px |
| `gap-list` | 4 px | | `row-padding` | 12 px |
| `gap-controls` | 8 px | | `panel-padding` | 16 px |
| `gap-panels` | 12 px | | `page-padding` | 24 px |

`gap-stack` text, `gap-list` lists, `gap-controls` toolbars, `gap-panels` panels; containers
own padding.

### Layout

- **Sidebar and header** — `sidebar-width` 248 px, `space-lg` padding, `gap-panels`;
  group labels `font-body` 700 at `group-header-height` above a `stroke-thin` divider;
  never fluid. Header is a wrapping `FlexboxLayout`, height `max(header-height` 88 px`,
  content)`, `page-gutter`; title/icon/badges first, actions wrap right-aligned. Subtitle
  is `preferred-width: 0px`/`width: 100%`; below `header-compact-width` 780 px labels
  shorten but keep accessible text. Pending controls and status replace the subtitle.
- **Page column and shells** — reading column capped at `content-max-width` 1100 px and
  centered; `page-gutter` is `max(page-padding, (main_width - content-max-width) / 2)`,
  `content-inner-width` is `main_width - page-gutter * 2`. Page branches bind
  `width: root.main_width`; a percentage collapses a rebuilt shell under a banner.
  Nested-layout panels take an explicit `root.content-inner-width`.
- **Tabs and workspaces** — tabs are wrapping `ToolButton` chips at `page-gutter` forming
  an accordion (one open, first initially). Rules use a two-pane split at
  `rules-list-width` 320 px, Match first. Keybinds use a searchable list plus a detail page
  (Back, breadcrumb, full chord, action, source, a `Submap` layer, a conditional conflict
  panel, Change action/chord, Delete, advanced fields); **New keybind** opens the only
  new-binding editor. The detail page's `Submap` line is the strict `submap[name]` chord
  prefix: the key must start with `submap[` (no leading whitespace), the name runs to the
  first `]`, and one comma may follow; the table's `submap = "…"` key is a post-action
  transition and a separate field.
- **Window and status** — preferred 1180 × 780, minimum 920 × 600; `window-max-width`
  100000 px prevents winit capping at 920 px. No footer; the Dashboard shows version,
  option count, config path, and diagnostics. File Routing uses `file-route-label-width`
  190 px and a **Use main config** notice before a later same-kind rule; banners use
  `page-gutter`, and the **Config files** card validates only on Load.

### Radius

| Token | Value | | Token | Value |
| --- | --- | --- | --- | --- |
| `radius-sm` | 3 px | | `radius-xl` | 12 px |
| `radius-md` | 6 px | | `radius-pill` | 999 px |
| `radius-lg` | 9 px | | | |

`sm` dots, `md` controls, `lg` rows, `xl` panels, `pill` badges/toggles. Runtime scale from
`appearance.corner_radius`: `xl` 1.2×, `lg` 0.9×, `md` 0.6×, `sm` 0.3×, capped at 20 px;
zero squares every surface. Inner radius is one step smaller.

### Typography

| Token | Value | | Token | Value |
| --- | --- | --- | --- | --- |
| `font-mini` | 11 px | | `font-title` | 16 px |
| `font-caption` | 13 px | | `font-header` | 22 px |
| `font-body` | 14 px | | | |

`mini` badges/paths, `caption` descriptions/buttons, `body` labels/inputs, `title` section
titles, `header` page title. Weights 400 body, 600 labels/buttons/badges, 700 page title.
`font-mono` values/raw TOML; `font-family` follows the system UI font. Icons 12/16/20/24 px;
borders `stroke-thin` 1 px.

| Token | Value | | Token | Value |
| --- | --- | --- | --- | --- |
| `raw-line-height-factor` | 1.35 | | `raw-advance-probe-chars` | `raw-advance-probe.character-count` |
| `raw-advance-probe` | 400 ASCII digits | | | |

The factor is shared by gutter, band, and text; the probe measures one mono advance.

### Color roles

Use roles, never hex.

| Role | Use | | Role | Use |
| --- | --- | --- | --- | --- |
| `surface` | window/page | | `primary`/`on-primary` | selection, action |
| `surface-container-lowest` | editor wells | | `primary-container` | subtle selected |
| `surface-container-low` | sidebar/header | | `secondary`/`on-secondary` | preview, restart |
| `surface-container` | rows/cards | | `secondary-container` | preview banners |
| `surface-container-high` | hover/inset | | `error`/`on-error` | validation, conflict |
| `on-surface` | primary text | | `error-container` | error fill |
| `on-surface-variant` | secondary text | | `hover` | hover wash |
| `outline` | focus, dividers | | `shadow`, `scrim` | overlays only |
| `outline-variant` | 1 px borders | | | |

Hover changes background only; active uses `primary`/`on-primary`; `error` is for
validation/conflicts; disabled is opacity 0.4. The seven syntax hues are the roles-only
exception; chrome uses roles.

### Raw editor inks

Fixed hues pass through `raw-ink` (55% toward black on a light editor, unchanged on dark);
`raw-comment` is `on-surface-variant` (6.00:1 on the caret band in the dark fallback; every
hue is AA at 13 px). Do not add a hue without that check.

| Token | Value | | Token | Value |
| --- | --- | --- | --- | --- |
| `raw-plain` | `on-surface` | | `raw-number` | `#ff9e64` via `raw-ink` |
| `raw-comment` | `on-surface-variant` | | `raw-bool` | `#e0af68` via `raw-ink` |
| `raw-header` | `#bb9af7` via `raw-ink` | | `raw-date` | `#2ac3de` via `raw-ink` |
| `raw-key` | `#7aa2f7` via `raw-ink` | | `raw-caret` | `on-surface` |
| `raw-operator` | `#89ddff` via `raw-ink` | | `raw-selection` | `primary.with-alpha(0.4)` |
| `raw-string` | `#9ece6a` via `raw-ink` | | `raw-transparent-ink` | `#00000000` |

`plain` unclassified/fallback; `comment` `#`; `header` `[table]`/`[[array]]`; `key` before
`=`; `operator` `=`, brackets, commas; `string` basic/literal/multiline; `number` ints/
floats; `bool` true/false; `date` date/time; `caret` steady; `selection` translucent;
`transparent-ink` input glyphs and selection foreground under runs.

### Control sizes

| Token | Value | | Token | Value |
| --- | --- | --- | --- | --- |
| `control-height-sm` | 28 px | | `row-height` | 72 px |
| `control-height` | 32 px | | `row-height-md` | 44 px |
| `control-height-lg` | 38 px | | `row-height-sm` | 52 px |
| `icon-button` | 24 px | | `row-height-xs` | 32 px |
| `badge-height` | 18 px | | `group-header-height` | 36 px |
| `badge-height-sm` | 16 px | | `stat-card-height` | 88 px |
| `sidebar-item-height` | 34 px | | `diagnostic-height` | 64 px |

`control-height` buttons/inputs/steppers; `sm` chips; `lg` search; `icon-button` icons.
`row-height` 72 px with the Advanced path (60 without); `md` action, `sm` keybind, `xs` raw.
Toggle: 44 × 24, knob 18, inset 3.

Widths: `window-max-width` 100000; `field-width` 220; `field-width-lg` 340;
`text-control-width` 230; `slider-width` 150; `slider-value-width` 56;
`slider-value-box-width` 64; `keybind-column-width` 120; `action-name-width` 260;
`action-arg-label-width` 120; `rule-index-width` 22; `raw-list-width` 250;
`raw-gutter-width` 48; `file-route-label-width` 190; `config-path-width` 190;
`value-chip-min-width`/`max-width` 52/240; `picker-detail-width` 170; `list-height` 216;
`keybind-conflict-max-height` 72; `dialog` 620 × 520; `watch-interval` 1000 ms;
`enum-menu-rows` 8. Composer body:
`min(preferred, max(action-composer-max-height` 48 px`, window height ×
action-composer-height-share` 0.15)))`.

### Motion

| Token | Value | | Token | Value |
| --- | --- | --- | --- | --- |
| `motion-fast` | 120 ms | | `motion-settle` | 200 ms |
| `motion-base` | 160 ms | | | |

`fast` hover/toggle, `base` group fold, `settle` one-shot scroll correction after a fold.
Only the fold animates layout (`height`, `ease-in-out`).

## Component anatomy

- **Sidebar** — `sidebar-item-height` items at `radius-lg`; selected `primary`/`on-primary`,
  inactive `on-surface`/`on-surface-variant`; group labels `font-body` 700 at
  `group-header-height` above a `stroke-thin` divider. Star-and-dot mark;
  24 × 24 line icons in `ui/icons/`, 1.8 px stroke, `Image.colorize`.
- **Search / scrollbar** — `control-height-lg` search at `radius-lg`, Clear `icon-button`;
  `FlatScrollView` handles are `space-xs`, `radius-pill`, `outline-variant` 55%, no track.
- **Button / input / slider** — `control-height` at `radius-md`; inputs use
  `surface-container-high` with mono values; steppers use `field-width`. `slider-width`
  track at `space-xs`/`radius-pill`; value box at `slider-value-box-width` ×
  `control-height-sm`, `primary` border while editing. It opens on double-click or "Edit
  <label>"; Enter/focus loss commits, Escape cancels, values clamp to bounds. Editable rows
  show a `badge-height-sm` bounds badge; read-only/table/workspace rows have none.
- **Toggle / chip / badge** — toggle `toggle-width` × `toggle-height` with `toggle-knob` at
  `toggle-inset`; chip `control-height-sm`; badge `badge-height`, `radius-pill`,
  `font-mini` 600, accents paired with text.
- **Composer** — `surface-container` panel at `radius-lg`/`stroke-thin`; `control-height`
  rows with an `action-arg-label-width` label and a preset dropdown or input. Optional rows
  get Clear, required rows disable Apply; open-ended lists end with `Custom…`; a workspace
  row adds a **Name** `ToolButton` for `--name`; typing and selection use separate
  callbacks.
- **Group / row** — group `radius-xl`/`surface-container`, title at `group-header-height`,
  one open; row 60 px (`row-height` 72 px with Advanced path), `card-padding`, inset
  divider, Preview/reset before the control, `.enabled` first.
- **Notice / list / workspace** — `Needs <prerequisite>` badge plus a wrapped `font-caption`
  line in `Theme.secondary` (informational notices have no badge); list editor uses inset
  `control-height` rows; workspace model uses `EnumSelect`, a 1–64 `NumberSlider` or
  `ListControl`, a reserved hint, and a `min_workspaces` conflict prefix.
- **Other rows and cards** — keybind/rule `row-height-sm`, chord at `keybind-column-width`;
  action `row-height-md`; raw file `row-height-xs`; diagnostic `diagnostic-height`; stat
  `stat-card-height`; page panel `radius-xl`; empty state `surface-container`, `space-xl`.
  The selected rule's detail appends `· cast-target selector is not evaluated` (or
  startup, or both) when the rule uses a selector the live tester cannot evaluate.
- **Keybind conflict panel** — mounted only above count 0, between the detail summary/hint
  and the action buttons, so a conflict-free page does not shift. `surface-container` panel
  at `radius-lg`, `stroke-thin` `error` border, `panel-padding`, `gap-controls`; header
  `1 conflict`/`N conflicts` in `error` `font-body` 600 and fixed; the peer list below it
  scrolls inside `keybind-conflict-max-height` 72 px, so a long list cannot displace the
  action row. Body `font-caption` `font-mono`, `word-wrap`, one
  `chord · layer · source · action` line each, the chord being the full TOML key and `-`
  marking an empty layer. Peers are grouped by layer plus normalized chord, so a bare key
  and a `submap[NAME],` binding never appear together; normalization folds modifier names,
  order, and keysym case, so `Super+K` and `Super+k` conflict; `super`, `logo`, and `win`
  mean Super, `meta` is not an alias, and a spaced `Super + K` never normalizes. The panel
  width is fixed at `content-inner-width - panel-padding * 2` (591 px at the 920 px
  minimum) rather than stretched, because a nested `VerticalLayout` would otherwise clamp
  it to a short peer list. The header announces "…these bindings use the same chord after
  normalization" and the body "Conflicting bindings: …";
  the panel must leave Change action/Change chord/Delete reachable at the minimum window.
- **Raw editor** — inset well at `radius-lg`, mono `font-caption`; `raw-gutter-width` gutter
  beside a `FlatScrollView` + `TextInput` (`single-line: false`); numbers at
  `raw-line-height-factor`, `accessible-role: none`; caret-line band; PageUp/PageDown via
  `page-height`; deferred diagnostics jump. Runs overlay at `x = column × raw-advance`,
  `y = line × line-height`; glyphs use `raw-transparent-ink`, selection `raw-selection`, a
  steady caret and IME chip draw outside. Overlays are `accessible-role: none`; the input
  label "Raw TOML" is the only accessible text.

## Accessibility

- Every interactive control exposes `accessible-role`, `accessible-label`, and a default
  action; reduced labels keep full accessible text.
- The slider editor exposes "Edit <label>" and "Allowed range …".
- Overlays are `accessible-role: none`; the raw `TextInput` is the only accessible text.
- Controls keep single-step keyboard/assistive operation; keybind actions carry full text.
- Accessibility is basic: keyboard navigation and screen-reader coverage remain partial.
