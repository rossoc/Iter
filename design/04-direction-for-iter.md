# 04 – Direction for Iter

**Status: built** (`iter serve`), with the differences noted below. The
sheet is `/v2.css`: `src/web/v2.css` (tokens, themes, links, focus, motion)
plus one `ui/<component>.css` per component, concatenated. Constraints kept:
**no web-font CDN, no JS beyond `board.js` and `org.js`.**

**Mood:** *calm workshop.* Warm neutrals, one ink-blue accent, precise
type, hairlines. It should feel like a well-made paper planner rendered by
Linear.

## 1. Tokens

Built as follows (`src/web/v2.css`). The tokens are scoped on the `.v2`
wrapper that `frame` writes, not on `:root`; only `--bg` is on `:root`
(the body outside `.v2` paints it). The layout tokens sit on `html`, because
`scroll-padding-top` can only be set there.

```css
:root { --bg: #fbfaf8; }                         /* page (dark: #24283b) */
.v2 {
  color-scheme: light dark;                      /* native controls follow the theme */
  --bg-2:#f4f2ee; --bg-3:#ebe8e2;                /* cards and panels; hover, chips */
  --line:#e4e0d8; --line-2:#d3cec4;              /* hairline; dashed boxes, separators */
  --control-line:#857f76;                        /* border of a control and of a link's rest line: 3:1 or more */
  --fg:#1d1c1a; --muted:#6f6b64; --faint:#76716a;/* muted is all text; faint only decoration (separators, icons) */
  --accent:#3b5bdb; --accent-tint:color-mix(in oklab, var(--accent) 12%, var(--bg)); --on-accent:#fff;
  --ok:#14783a; --danger:#b42318;
  --font:"Inter","InterVariable",system-ui,...;  --mono:ui-monospace,"JetBrains Mono",...;
  --shadow; --shadow-lift;
  --r-sm:4px; --r-md:8px; --r-lg:12px; --r-pill:999px;
  --ease-out:cubic-bezier(.22,1,.36,1);  --fast:150ms; --med:250ms; --slow:350ms;
  --line-w:2px;                                  /* the accent line of links and tabs */
  --touch:44px; --main-w:1180px; --main-pad-max:72px; --main-pad:clamp(20px,5vw,72px); --measure:68ch;
}
```

**Dark theme: Tokyo Night**, matching the terminal, not the near-black with
a blue accent first proposed: `--bg #24283b`, `--bg-2 #1f2335`, `--bg-3
#292e42`, `--line #32344a`, `--line-2 #444b6a`, `--control-line #737aa2`,
`--fg #a9b1d6`, `--muted #9699a8`, `--faint #8c90a3`, `--accent #ff9e64` (the
orange), `--on-accent #24283b`, `--ok #9ece6a`, `--danger #f7768e`, no shadow.
It follows `prefers-color-scheme`; there is no `data-theme` switch.

**Tokens that exist beyond that** (each set on the component that uses it, or
on `html` for the layout ones): `--head-gap` (space under a page header and
tabs, 36px), `--edge-w` (4px) with `--q1` / `--q2` (the two halves of a
priority edge), `--form-gap`, `--num-w`, `--quad-gap`, `--quad-min`,
`--info-aside`, `--info-gap`, `--info-body` (derived from `--main-w`),
`--label-w` (hour labels), `--control-h`; layout on `html`: `--bar-h` (top bar,
52px), `--sticky-head-h` (76px), `--pickbar-h` (164px), `--sticky-h` (what a
page keeps sticky under the bar; 0 when narrow or short), `--stick-top`
(`--bar-h` + 24px, where an aside sticks). Breakpoints stay literal (a media
query cannot read a token); the list is a comment at the top of `v2.css`.

**Type scale** (task 179, P12): `--t-label` .6875rem, `--t-small` .8125rem,
`--t-body` .9375rem, `--t-title` 1.25rem, on `:root` in `base.css`; every font
size reads one of them but for the exceptions P17 lists.

**Not built:** the `--s1..--s7` spacing scale (spacing is literal, on a 4px
base), `--ease-std`, the grain texture, `@view-transition`, `<kbd>`,
and `form:has(:invalid)`.

Components never name a color directly: they read tokens.

## 2. Typography

- Body `var(--t-body)`/1.55 (15px; the four `--t-*` tokens of section 1), with
  `font-feature-settings: "cv11", "ss01"` if Inter is installed locally.
  Otherwise the system font is fine. **Don't fetch fonts.**
- Headings: `font-weight: 600; letter-spacing: -.02em; text-wrap: balance`.
  The page `h1` is `clamp(2rem, 1.4rem + 2vw, 3rem)`, 650, `-.035em`.
- Labels and eyebrows (breadcrumb, section labels, table `th`): the one
  `.label` class, 11px (`.6875rem`), 600, `uppercase`, `letter-spacing: .09em`,
  `color: var(--muted)`.
- **All times, durations and counts**: `font-family: var(--mono);
  font-variant-numeric: tabular-nums`. The board's `.slot` and the agenda's
  `.label` both qualify.
- Line length: prose is `max-width: var(--measure)` (68ch); `main` is `--main-w` (1180px). Boards use the full width.

## 3. Components

**Links.** In content, a 1px `--control-line` line at rest (so a link reads
as one without hover); on hover or focus a 2px accent line slides in from the
left over it (background size animates), and out to the right on leave.
The nav bar and breadcrumb links have no line. Forced colors: underline.

**Sidebar.** Not built as proposed and since removed: there is a top bar with
the brand (a link to Home) and the nav (Projects, Boards, Agents, Instructions,
Settings), the breadcrumb and tabs under it. The
current nav item is `--accent-tint` with `--accent` text.

**Top header.** Sticky, translucent and frosted:
```css
header.top { position: sticky; top: 0; z-index: 10;
  background: color-mix(in srgb, var(--bg) 80%, transparent);
  backdrop-filter: saturate(1.4) blur(12px); }
```

**Tabs.** An underline that slides: it sits under the current tab; hovering
or focusing another moves it there (the current line slides out to the right,
the new one in from the left; `--slow`, `--ease-out`).

**Pills and status.** Glyph plus text, in the UI's words (P11):
`○ queued`, `◐ work in progress` (accent), `✓ done` (ok). The glyphs are
inline SVG. `queue`, `wip` and `done` stay the CLI's values.

**Buttons.** Primary: accent fill, `--r-md`, `padding: 6px 14px`,
`font-weight: 550`. Secondary: `--bg-2` fill plus a `--line-2` border.
`:active { transform: translateY(1px) }`. `:focus-visible { outline: 2px
solid var(--accent); outline-offset: 2px }` (an outline everywhere, also on
controls). The secondary border is `--control-line`, not `--line-2`.

**Inputs.** `border: 1px solid var(--line-2); border-radius: var(--r-md)`.
On focus: the accent outline as everywhere. The border is `--control-line`.

**Cards (board).**
```css
.card { background: var(--bg); border: 1px solid var(--line);
  border-left: 4px solid var(--q, var(--line-2));  /* --edge-w */
  border-radius: var(--r-md); box-shadow: var(--shadow);
  transition: transform var(--fast) var(--ease-out), box-shadow var(--fast) var(--ease-out); }
.card:hover { transform: translateY(-1px); box-shadow: var(--shadow-lift); }
.card.u  { --q: var(--urgent); }
.card.i  { --q: var(--important); }
.card.ui { --q: var(--both); }
```
A colored **left edge** instead of a 35% fill (the Amie and Notion Calendar
pattern) keeps the board readable when it's full. *Implemented:* 4px (`--edge-w`), not 3px, and a card with both flags shows the two colors one above the other.

**Matrix.** Number the quadrants, as in
`1 Do first · 2 Plan · 3 Delegate · 4 Eliminate` (the numbered-section
pattern from 01; "Plan", not "Schedule", so the word stays the agenda's
verb). *Implemented (`/board/{id}/matrix`):* no fills at rest. Each quadrant
is a hairline box with a 4px **top edge** in the board's priority colors
(the same colors as a card's 4px left edge, `ui/edge.css`), a circled 1-4
numeral, the name (600, -.015em, as a card group's heading), a count and its
rule as a small label ("Important, urgent"). The inner list has no box while
it holds cards; it is dashed when empty, and dashed with the accent tint
while a card is over it (`.over`).

**Agenda.** Hour rows separated by hairlines only, with the hour label in
mono. Add a **now line** positioned by the server:
`<div class="now" style="--at: 0.42">`, where `top: calc(var(--at) *
100%)`, a 2px accent line and an 8px dot (`--dot`). This needs no JS.

**Reports.** Use Gothub's proportion bar for time per task:
```html
<div class="bar"><span style="width:62%;--c:var(--accent)"></span><span style="width:38%;--c:var(--faint)"></span></div>
```

**Empty states.** Two shapes, both `--muted` text: a quiet line
(`empty_line`, "No tasks yet.") and, for a whole page with nothing on it, a
box with a dashed `--line-2` border, a 28px icon and a hint, with no action
link (Home, Boards). Wording (P9): "No X yet." for a list that fills up over
time, "No X match." for a search or filter, "No X in this Y." for a period
or place ("No tasks in this quadrant."); the board's lists say "No important
tasks.", "No urgent tasks.", "No other tasks.", "No unplaced tasks.".

**Texture (optional).** *Not built.* A barely-there grain on `body::before`
(inline SVG `feTurbulence`) was proposed and left out.

### Consistency rules (task 179)

**Approved 2026-12-02** by the user as proposed, and built (task 179) but
P16, approved 2026-12-03 and built by task 152. Each rule says what the user saw **before** (the
code then, and shots of the pages it touches: *Today*) and the **rule**
(*Proposal*). The router tests of `crates/iter-web/src/consistency_tests.rs`
hold P1-P15. The shots are 1280x900, light, made by
`crates/iter-web/src/shots_tests.rs` from a seeded scratch store:
`ITER_SHOTS=design/04-shots/before cargo test -p iter-web shots_tests`, and
`ITER_SHOTS=design/04-shots/after` for the built pages. The paths in the
rules are under `04-shots/before/`; the same names under `04-shots/after/`
show the result: [board-agenda](04-shots/after/board-agenda.png),
[board-matrix](04-shots/after/board-matrix.png), [pick-agenda](04-shots/after/pick-agenda.png),
[pick-matrix](04-shots/after/pick-matrix.png), [org-tasks](04-shots/after/org-tasks.png),
[org-info](04-shots/after/org-info.png), [org-settings](04-shots/after/org-settings.png),
[org-report](04-shots/after/org-report.png), [project-tasks](04-shots/after/project-tasks.png),
[project-info](04-shots/after/project-info.png), [project-no-org](04-shots/after/project-no-org.png),
[task-info](04-shots/after/task-info.png), [board-settings](04-shots/after/board-settings.png),
[projects](04-shots/after/projects.png), [boards](04-shots/after/boards.png),
[agents](04-shots/after/agents.png), [settings](04-shots/after/settings.png),
[modal-new-task](04-shots/after/modal-new-task.png), [modal-new-task-org](04-shots/after/modal-new-task-org.png),
[modal-new-project](04-shots/after/modal-new-project.png), [modal-new-session](04-shots/after/modal-new-session.png),
[modal-share](04-shots/after/modal-share.png), [error-404](04-shots/after/error-404.png),
[error-400](04-shots/after/error-400.png).

The source was `doc/review_design_consistency.md`, but the code has moved
since: the Edit button is now a **Settings** tab, the folder picker page is
now the system's own chooser (a folder button on Base path), and an
unmatched path already gets the 404 page. "Today" below is the current code.

**P1. Dismiss.**
*Today:* a form's Cancel is a text link right after the primary button
(`ui/form.rs:17`); the pick bar's Cancel is a small bordered button
(`ui/pick_bar.rs:35`); a pop-up has three exits: the ✕
(`ui/modal.rs:23`), the backdrop (`ui/modal.rs:19`), plus its form's own
Cancel (`parts/create.rs:96,188`, `pages/org/share_dialog.rs:251,297`, the
note, session and instruction pop-ups). Shots: [settings](04-shots/before/settings.png),
[project-settings](04-shots/before/project-settings.png),
[pick-agenda](04-shots/before/pick-agenda.png), [pick-matrix](04-shots/before/pick-matrix.png),
[modal-new-task](04-shots/before/modal-new-task.png), [modal-new-project](04-shots/before/modal-new-project.png),
[modal-new-session](04-shots/before/modal-new-session.png), [modal-share](04-shots/before/modal-share.png).
*Proposal:* **Cancel is always a text link (`.u`), right after the
primary button**: on pages and in the pick bar (its Cancel stops being a
button; Unschedule, a command, stays one). **A pop-up closes by its ✕**
(and Esc, and the backdrop); its form has no Cancel.

**P2. Tabs.**
*Today:* Organization: Info, Projects, Tasks, Notes, Report, Settings.
Project: Info, Tasks, Notes, Wiki, Settings. Task: Info, Sessions, Agents,
Notes, Settings. Board: Agenda, Eisenhower matrix, Info, Settings. Info is
first and the default on organizations and projects
(`parts/sections.rs:62,107`), last but one on boards
(`parts/board_header.rs:34`), where Agenda is the default. Settings is last
everywhere. Shots: [org-info](04-shots/before/org-info.png),
[project-info](04-shots/before/project-info.png), [task-info](04-shots/before/task-info.png),
[board-agenda](04-shots/before/board-agenda.png), [board-info](04-shots/before/board-info.png),
[org-tasks](04-shots/before/org-tasks.png).
*Proposal:* **the first tab is the default and is the work; Info sits just
before Settings; Settings is last.** Organization: Tasks, Projects, Notes,
Report, Info, Settings. Project: Tasks, Notes, Wiki, Info, Settings. Board:
Agenda, Matrix, Info, Settings (the tab says "Matrix"; the page's h2 can
keep "Eisenhower matrix"). Task: unchanged (Info, Sessions, Agents, Notes,
Settings), listed as an exception (P17): a task's Info *is* its work.

**P3. The line above the h1.**
*Today:* eyebrows "Board" over "Boards" (`pages/board/boards.rs:35`),
"Global" over Settings, Agents and Instructions (`pages/site/settings.rs:169`,
`pages/agent/agents.rs:65`, `pages/agent/instructions/list.rs:46`),
"By organization" over Projects (`pages/site/projects.rs:41`),
"Organization" over an organization (`pages/org/org.rs:209`), "Project"
over a project with no organization but crumbs "Acme / Project" over one
with (`pages/project/project.rs:124,134`); crumbs "Acme / app / Task" over a
task (`pages/task/task.rs:155`); crumbs "Boards / {current tab}" over a board
(`parts/board_header.rs:49`, `pages/board/board_edit.rs:21`); a lone
"Organization" crumb over its Settings (`pages/org/org_edit.rs:49`). Home
is the chat and has no header. Shots: [home](04-shots/before/home.png), [boards](04-shots/before/boards.png),
[projects](04-shots/before/projects.png), [settings](04-shots/before/settings.png),
[agents](04-shots/before/agents.png), [instructions](04-shots/before/instructions.png),
[org-info](04-shots/before/org-info.png), [org-settings](04-shots/before/org-settings.png),
[project-info](04-shots/before/project-info.png), [project-no-org](04-shots/before/project-no-org.png),
[task-info](04-shots/before/task-info.png), [board-agenda](04-shots/before/board-agenda.png),
[board-settings](04-shots/before/board-settings.png).
*Proposal:* **an entity page shows crumbs of its ancestors only, rooted at
the nav page that lists it; never the page's type ("Project", "Task") nor
its current tab (the tab row says it).** Organization: "Projects". Project:
"Projects / Acme" (or "Projects" with no organization). Task: "Projects /
Acme / app". Board: "Boards". Agent run: "Agents / {task}". **A top-level
page (Projects, Boards, Agents, Instructions, Settings) has no line above
its h1**; what the eyebrow said moves into the lede if it is needed.

**P4. Add and edit.**
*Today:* changing an entity is its Settings tab (the Edit header button is
gone); adding to a list is the list's first row, "New task…", "New
project…", "New session…", "New note…", "New agent…", "New
instruction…" (`ui/task_table.rs:37`, `ui/project_list.rs:41`,
`ui/sessions_table.rs:81`, `pages/task/task.rs:177`,
`pages/agent/task_agent.rs:556`, `pages/agent/instructions/list.rs:12`); the
dead `add_button` is gone. `page_header` still has a `head-actions` slot
that no page fills (`ui/page_header.rs:29`). Shots:
[project-tasks](04-shots/before/project-tasks.png), [org-projects](04-shots/before/org-projects.png),
[task-sessions](04-shots/before/task-sessions.png), [project-settings](04-shots/before/project-settings.png).
*Proposal:* already one rule; write it down: **to change the entity, its
Settings tab (last); to add to a list, the list's first row "New X…"; the
ellipsis means a pop-up follows.** The page header carries no actions: the
empty `head-actions` slot goes. Exception (P17): "Today's note…" creates the
note at once (`ui/notes.rs:28`).

**P5. Surfaces.**
*Today:* creating from a list is a pop-up over that list (New task, New
project, New session, New note, New agent, New instruction); changing is the
Settings tab, a page; the folder picker page is gone: Base path has a folder
button that opens the system's chooser (`ui/field.rs:104`, shown only with
script). Shots: [modal-new-task](04-shots/before/modal-new-task.png),
[modal-new-project](04-shots/before/modal-new-project.png), [task-settings](04-shots/before/task-settings.png).
*Proposal:* write it down: **create is a pop-up over the list it adds to,
change is the entity's Settings tab, there is no third surface.** No code
change.

**P6. What a pop-up asks.**
*Today:* New task asks Project (from an organization), Name, Description,
Status, Tags, Start, Duration, GitHub issue and Branch prefix
(`parts/create.rs:179`, `parts/task_fields.rs:16`); New project asks Name,
Description, Base path and the six Settings (GitHub, tmux, Auto branch,
Branch template, Default branch, GitHub project; `parts/create.rs:91`,
`parts/settings_fields.rs:14`). Shots: [modal-new-task](04-shots/before/modal-new-task.png),
[modal-new-task-org](04-shots/before/modal-new-task-org.png), [modal-new-project](04-shots/before/modal-new-project.png).
*Proposal:* **a pop-up asks only what is needed to start**: New task:
Project (when there is a choice), Name, Description. New project: Name,
Description, Base path. The rest take their defaults (the template, the
organization's settings) and are changed on the Settings tab.

**P7. Create and Save.**
*Today:* New and Settings share the Base path field with its folder button
(`parts/form_groups.rs:31`), so the missing "Choose…" is settled. The
pop-ups submit with "Create project", "Create task", "Create" (instruction),
"Add note", "Add session"; pages with "Save".
*Proposal:* **a pop-up submits with "Create {thing}", a page with
"Save"**: "Create", "Add note" and "Add session" become "Create
instruction", "Create note" and "Create session".

**P8. Settings tab heading.**
*Today:* the old "Edit" crumb and "Edit {name}" h1 are gone: a Settings tab
has the entity's name as h1, its crumbs and its tab row
(`parts/edit_page.rs:53`). Its crumbs inherit P3's faults ("Boards /
Settings", the lone "Organization"). Shots: [org-settings](04-shots/before/org-settings.png),
[board-settings](04-shots/before/board-settings.png), [task-settings](04-shots/before/task-settings.png).
*Proposal:* write it down: **the Settings tab is a tab of the entity's
page: same h1, crumbs and tab row as the others.** P3 fixes the crumbs.

**P9. Empty states.**
*Today:* "No X yet." holds for most lists ("No tasks yet.", "No projects
yet.", "No sessions yet.", "No notes yet.", "No boards yet.", "No days
yet."), and "No X match." for a search ("No tasks match.", "No projects
match.", "No pages match."). Breaking it: "No important tasks waiting.",
"No urgent tasks waiting.", "Nothing in the backlog."
(`pages/board/agenda_cards.rs:106-116`), "Everything is placed."
(`pages/board/matrix.rs:121`), "Nothing placed here." (`ui/quadrant.rs:33`;
Empty states above still says "Nothing to do first."), "No sessions in this period."
(`pages/org/org_report.rs:260`), "No agent has worked on any task yet." /
"on this task yet." / "No agent has been given this instruction yet."
(`pages/agent/agents.rs:67`, `pages/agent/task_agent.rs:557`,
`pages/agent/instructions/page.rs:142`). Shots: [board-agenda](04-shots/before/board-agenda.png),
[board-matrix](04-shots/before/board-matrix.png), [board-empty](04-shots/before/board-empty.png),
[org-report-empty](04-shots/before/org-report-empty.png), [agents](04-shots/before/agents.png).
*Proposal:* **three shapes: "No X yet." for a list that fills up over
time, "No X match." for a search or filter, "No X in this Y." for a period
or place.** Agenda lists: "No important tasks.", "No urgent tasks.", "No
other tasks." (P10). Matrix: "No unplaced tasks.", a quadrant "No tasks in
this quadrant.". Report: unchanged. Agents: "No agents yet.". A page whose
body is one text, not a list ("Nothing written yet.", "Nothing printed
yet.", "Nothing written on this day.", the wiki's "Nothing pending…") and
the boxes that also say how to start ("No boards yet. Create one with…")
are exceptions (P17).

**P10. One noun per board place.**
*Today:* Agenda: the side column is "Unscheduled" and holds "Overdue",
"Important, not scheduled", "Urgent, not scheduled" and "Backlog" (the
flagless rest); the card action is "Schedule" or "Move"; the skip link
"Skip to unscheduled tasks" (`pages/board/agenda_cards.rs:15,19,106-116`,
`pages/board/agenda.rs:152`). Matrix: the side column is "Backlog" (not yet
placed in the matrix), the card action "Place" or "Move", the skip link "Skip
to the backlog" (`pages/board/matrix.rs:65,73,117-139`). So "Backlog" means
two different things. Shots: [board-agenda](04-shots/before/board-agenda.png),
[board-matrix](04-shots/before/board-matrix.png), [pick-agenda](04-shots/before/pick-agenda.png),
[pick-matrix](04-shots/before/pick-matrix.png).
*Proposal:* **each board view names its place with its own verb, and
"Backlog" goes.** Agenda: "Unscheduled" holding Overdue, Important, Urgent,
Other; action "Schedule" / "Move". Matrix: "Unplaced"; action "Place" /
"Move"; skip link "Skip to unplaced tasks"; a task moved out reads "Moved
… to Unplaced".

**P11. Status words.**
*Today:* section 3 (Pills and status) says `○ queue`, `◐ wip`, `✓ done`;
the UI says "queued", "work in progress", "done"
(`crates/iter-core/src/models/task.rs:31-33`). Shots: [task-settings](04-shots/before/task-settings.png),
[project-tasks](04-shots/before/project-tasks.png).
*Proposal:* **the UI's words are the rule; the doc follows** (queue / wip /
done stay the CLI's values).

**P12. Type scale.**
*Today:* literal sizes only: `.875rem` ×25, `.8125rem` ×24, `.75rem` ×7,
`.9375rem` ×6, `1.0625rem` ×5, `1rem` ×4, `1.125rem` ×4, `1.25rem` ×2,
`1.375rem` ×2, `.6875rem` ×2, plus the h1 clamp, the chat's clamp and a few
`em`. Shots: every page.
*Proposal:* **four tokens: `--t-label` .6875rem (labels, eyebrows), `--t-small`
.8125rem (absorbs .75 and .875), `--t-body` .9375rem (absorbs 1rem),
`--t-title` 1.25rem (absorbs 1.0625, 1.125 and 1.375: pop-up, report and
day headings)**. The h1 clamp, the chat's clamp and the report's big number
are exceptions (P17). This changes sizes the user sees, mostly by 1px.

**P13. Segmented controls.**
*Today:* section tabs slide an accent underline (`ui/tabs.css`); the nav
slides an accent-tint pill (`ui/frame.css:7-13`); the report's period
presets slide a white pill with a shadow (`org.css:5-14`), its own copy;
Prev/Today/Next on the agenda and the report are bordered buttons
(`ui/day_nav.rs:49-51`, `pages/org/org_report.rs:154`). Shots:
[board-agenda](04-shots/before/board-agenda.png), [org-report](04-shots/before/org-report.png).
*Proposal:* **the underline chooses a section of the page; the pill chooses
among sibling pages or presets; commands are buttons.** The presets reuse
the nav's pill rule instead of their own; Prev/Today/Next stay buttons.

**P14. Every form is one form.**
*Today:* the folder picker page and its odd form are gone. The share and
push-preview pop-ups write their own actions row (`pages/org/share_dialog.rs:240-300`)
instead of `form_shell`'s required note and actions.
*Proposal:* **every form with a submit is a `form_shell`** (required note,
error box, actions); the share pop-up's two submit buttons are its
exception (P17) if `form_shell` cannot hold them.

**P15. Error pages and the nav.**
*Today:* a 404 or 400 is its own small document: the bar with the brand,
no nav, no footer (`layers/errors.rs:15-19`); an unmatched path such as
`/nope` already gets it. The nav item "Board" links to Boards
(`ui/frame.rs:9`). Settings is in the nav and in the footer's "Settings"
column (`ui/site_footer.rs:108-110`). Shots: [error-404](04-shots/before/error-404.png),
[error-unmatched](04-shots/before/error-unmatched.png), [error-400](04-shots/before/error-400.png),
[boards](04-shots/before/boards.png).
*Proposal:* **an error page is a page like the others**: the frame with nav
and footer. The nav item reads "Boards". The Settings duplication is left
to the footer task (#160).

**P16. Agenda density.**
*Today:* 24 hour rows; a side column with Overdue and three collapsible
lists, plus its fold; three ways to move a card (drag, the card's link, the
pick bar). Shots: [board-agenda](04-shots/before/board-agenda.png),
[pick-agenda](04-shots/before/pick-agenda.png).
*Proposal (task 152, approved 2026-12-03 by the user as written, and built):* **a done task stays in
its hour as history.** A task scheduled on the day and done keeps its card
in that hour row: translucent (no surface, no shadow, its priority edge
faded; the title and meta keep their colours, so the words keep their
contrast), and it says **Done** in words with the status glyph, so it is
told apart without colour or opacity. It has no move affordance: no drag
(`data-task`), no "Move"/"Schedule" link, never picked (a `?pick=` of a done
task shows no pick bar); its title still links to the task. A done task of
another day, or unscheduled, is on no list: the side column, its counts and
the matrix leave done tasks out. Everything else in density (the 24 rows,
the side column and its fold, the three ways to move) is **open: ask
before changing**. Shots after (the seed has "Review the crash reports",
done, in the 08:00 row): [board-agenda](04-shots/after/board-agenda.png),
and the board's new Retrospective tab, where that task reads 20 minutes late
but on time under the default grace (the end of the scheduled day):
[board-retrospective](04-shots/after/board-retrospective.png).

**P17. Exceptions.**
*Proposal:* **a page may break a rule above only where this section lists
the exception next to the rule, with its reason.** The ones approved:
- P2: a task's tabs start with Info, because a task's Info is its work.
- P4: "Today's note…" creates the note at once (there is nothing to ask).
- P9: a page whose body is one text says "Nothing written yet." (or
  printed, or pending); an empty box that also says how to start keeps its
  how-to.
- P12: the h1's clamp, the chat's clamp, the footer mark's clamp, the AI
  button's glyph (a `calc` on its box's size) and the report's big number
  are not on the scale; sizes in `em` follow their parent.
- P14: the share pop-up writes its own actions row, because it holds two
  submit buttons (Copy, Push) that script shows one at a time; it still
  carries the required note. The push preview is a `form_shell`.
- P14: the agent's run form (Run now, Save, Queue: `pages/agent/task_compose.rs`)
  and an instruction's Settings (Save, Use the inherited one, Back:
  `pages/agent/instructions/page.rs`) write their own actions row, because
  each holds several submit buttons that post a `do` value; `form_shell` has
  one submit (task 454).

## 4. Motion

- Hover and press: `var(--fast)` with `var(--ease-out)`. Panels and
  dialogs: `var(--med)`.
- Animate `transform` and `opacity` only.
- Everything behind: under `prefers-reduced-motion: reduce` every
  `transition-duration` is 0 (`v2.css`). The animations (the open session's
  dot, the report's flash) exist only under `no-preference`, so they need no
  reset.
- `@view-transition { navigation: auto; }`: *not built.*

## 5. Layout

- The sidebar grid was not built (see Components): one column, `main` at
  `--main-w` with `--main-pad` side padding; below 900px two-column parts
  stack and sticky parts turn static.
- Spacing is literal, not from `--s*` tokens (not built).
- `:has()` is used for the sticky tokens (`html:has(.sticky-head)`) and the
  tabs; `form:has(:invalid)` is not built.

## 6. Don'ts

Don't add a preloader, a custom cursor, scroll hijacking (Lenis), WebGL,
a web-font CDN or an icon font. Don't use emoji as UI icons, and don't put
color on anything that has no meaning.
