# Kaleidb design system

Kaleidb is an **Operate** surface: people come to finish a task (find a row, fix a value, run a query). Precision and restraint beat decoration. The brand shows up in the details: one accent, crisp type, quiet motion.

Two themes:
- **Graphite** (dark, the default): neutral greys and one mint accent. Dense, keyboard-first.
- **Daylight** (light): warm off-white with an indigo accent.

All values live in `src/styles/tokens.css` as CSS custom properties. Components never use raw hex values; they read tokens.

## Color tokens

| Token | Graphite (dark) | Daylight (light) | Use |
|---|---|---|---|
| `--bg` | `#0E0F11` | `#FBFAF7` | App canvas, title bar |
| `--surface-1` | `#131417` | `#F3F1EC` | Sidebar, secondary panels |
| `--surface-2` | `#17181C` | `#FFFFFF` | Main work area, grid |
| `--surface-3` | `#1D1F24` | `#FFFFFF` | Popovers, menus, dialogs |
| `--hover` | `#1F2125` | `#EFEDE7` | Row and item hover |
| `--line` | `#24262B` | `#E7E4DC` | Hairlines, grid lines |
| `--line-strong` | `#2F3238` | `#D6D2C8` | Input borders, emphasized dividers |
| `--text` | `#E6E7EA` | `#1F1E1B` | Primary text |
| `--text-2` | `#A4A8B0` | `#4A4740` | Secondary text |
| `--muted` | `#8A8F98` | `#6E6A61` | Labels, captions, metadata |
| `--faint` | `#5B6069` | `#A8A49A` | NULL values, disabled, placeholders |
| `--accent` | `#3DDC97` | `#5B5BD6` | Primary action, focus, active tab |
| `--accent-hover` | `#5BE6AA` | `#4B4BC4` | |
| `--on-accent` | `#0E0F11` | `#FFFFFF` | Text on accent fill |
| `--accent-soft` | mint 12% | indigo 10% | Selected rows, active chips |
| `--danger` / `--warning` / `--info` | `#F2555A` / `#F5B544` / `#7CC4FF` | `#D93036` / `#B7791F` / `#2F6FD0` | Status colors |

Syntax colors (`--syn-kw`, `--syn-num`, `--syn-str`, `--syn-fn`, `--syn-comment`) color both the editor and typed grid cells: numbers are always `--syn-num`, and NULL is always italic `--faint`.

**Database kind colors** are identity markers only (a 7px dot, a 2px tab underline). Never use them as fills behind text. Postgres `#4F8EF7`, MySQL/MariaDB `#F29111`, SQLite `#9AA4B2`, SQL Server `#E05A4F`, DuckDB `#FFD43B`, ClickHouse `#FADB14`, MongoDB `#3FB950`, Redis `#F25C54`, Qdrant `#A78BFA`, Chroma `#F472B6`.

**Environment colors** mark how dangerous a connection is: `prod` = danger, `staging` = warning, `dev` = accent, `local` = muted. A prod connection shows a 2px danger strip along the top of the work area, so you always know you're on prod.

## Typography

- UI: **Inter Variable**. Data and code: **JetBrains Mono Variable**. Both bundled, never fetched.
- Sizes: 11px (micro labels, status bar), 12px (secondary, grid headers), **13px (base UI)**, 12.5px mono (grid cells, editor), 15px (dialog titles), 20px (empty-state headline).
- Weights: 400 and 500 only, plus 600 for the logo.
- Numbers in the grid use `font-variant-numeric: tabular-nums` and are right-aligned.

## Space, shape, density

- 4px grid. Common gaps: 4, 8, 12, 16, 24.
- Radius: `--r-sm` 4px (chips, cells), `--r` 6px (controls), `--r-lg` 8px (panels, popovers, dialogs).
- Control height: 28px (compact UI), 32px in dialogs.
- Grid row height is set by density (`--row-h`): compact 24, default 28, comfortable 32.
- Shadows only on floating layers (`--shadow-pop`). Flat everywhere else.

## Motion

- `--dur-fast` 120ms (hover, press), `--dur` 180ms (popovers, panels), `--ease` `cubic-bezier(.2,.8,.2,1)`.
- Animate opacity and transform only. Respect `prefers-reduced-motion`.
- Never animate the data grid while scrolling.

## Interaction rules

1. **Keyboard-first, mouse-complete.** Every action is in the command palette (⌘/Ctrl+K) and is clickable. Shortcuts are shown in menus and tooltips with `<kbd>`.
2. **One primary button per view** (accent fill). Everything else is a secondary or ghost button.
3. **Nothing destructive happens silently.** Edits collect in a pending-changes tray that shows the generated SQL. A `DELETE` or `UPDATE` without `WHERE`, and any write on prod, needs explicit confirmation.
4. **Every long operation can be cancelled** and shows elapsed time in the status bar.
5. **Empty states invite action.** Each one has a headline, one line of explanation, and one verb button.
6. **Copy:** sentence case, verb-first buttons, no "please", no exclamation marks. Errors say what happened and what to do next.
7. **Focus is always visible:** a 2px `--accent` ring offset by 1px.
8. **Accessibility:** text meets a 4.5:1 contrast ratio, icon-only buttons have `aria-label`s, and nothing relies on color alone (environment badges also carry text).

## Iconography

Lucide icons (`lucide-svelte`) at 14px in dense UI and 16px in toolbars, with a 1.75 stroke width. No emoji.
