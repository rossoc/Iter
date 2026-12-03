# iter serve: pages

## Shared frame (every page)
- `ui::frame::frame`: the whole document (doctype, `<html lang="en">`, a `<head>` with charset, viewport, favicon, stylesheet and the `<title>`, the body, then its `footer` slot; task 440: topcoat 0.9 has no head slot and a layout renders before the page knows its title, so there is no root layout). Then, in the body: skip link, top bar (brand link to the chat at `/`; nav Projects, Board, Agents, Instructions, Settings; the current section has `aria-current`), one `main`, the document title "part - part - iter" ("Error: " first on a refused form). One `h1` per page. Pages call `parts::site_frame`, which has the same parameters and fills the slot with the site footer unless `chat_page` (the footer reads the database, which no `ui` component does). The stylesheet is `/style.css` (`base.css` tokens and themes, every component sheet, `org.css`); a page may add its own (`/org.css`).
- No sidebar and no design switch: the old design, its `?design=old` switch and `/style.css` were removed (`doc/web_cleanup.md`). `?design=` is now just an ignored query parameter.

## `/` Chat (home) and `/chat/{YYYY-MM-DD}`
- The voice conversations one day at a time (task 358; `pages/chat`, `ui/chat.{rs,css,js}`), on task 351's chat page (`site_frame` with `chat_page`: the AI button with `data-page="voice"`, no bottom chat, no site footer). `/` is the newest day that has transcripts; `/chat/{day}` any other (404 for a day without transcripts or a malformed date). The page takes the whole width.
- Left, a sidebar of the days with transcripts (`nav[aria-label=Days]`), newest first, labelled "Today", "Yesterday", then "Fri 28 Nov", each with its count of sessions; the day shown has `aria-current`. At 900px and below it is a strip of day chips that scrolls sideways above the day.
- Middle, `section.voice-page[data-voice-page]`: the day's `h1` (the date in full), then 351's log (`ui::voice::voice_log`, `[data-voice-log]`) of the day's sessions oldest first, each opened by its time (`li.voice-started.chat-session`, `id="s-HHMM[-n]"`, the transcript file's name) and followed by its turns as bubbles (`.voice-bubble.user` right, `.iter` left). With no transcripts at all, an empty state ("No conversations on this day yet."). Last, the composer band (`form.voice-dock[data-voice-page-send]`, POST `/voice/send`, field `text`), stuck to the window's bottom with the AI button inside its field, at the field's bottom right (task 403: the textarea's `div.field` draws the field's border and fill, the 32px button 4px in): `voice.js` sends it without leaving; in mic mode the field is hidden and the agent's state shows in its place as a status ("Listening…", "Thinking…", "Speaking…", "Ingesting…"; no field look, nothing to focus); without script its Send comes back to `/`. On the newest day `voice.js` shows the open conversation as it goes on; an older day carries `data-voice-before` and stays as it was. A day is shown whole: no Older/Newer paging.
- Right edge, the session index (`[data-chat-index]`): one tick per session (`<a href="#s-…">`, labelled with its time and first user line, shown beside the tick on hover or focus); the tick of the session in view is long and accent (`aria-current`, set by `chat.js`). Hidden at 900px and below.
- `chat.js` only marks the tick in view: the session in view is the last whose time is above 45% of the window (an IntersectionObserver tells when one crosses it, made again on `iter:live`). It asks the server nothing.
- The bubbles, here and in the bottom chat, are `voice.css`'s: the user's `--accent-tint` with `--fg` text, iter's `--bg-2` in a `--line` border, both 88% under a 32px backdrop blur (frosted).

## `/projects` Projects
- Header: `h1` "Projects" (no line above it, design/04 P3), a lede; one card per organization (name, first line of its description, its projects), then a "No organization" card of the projects with none. With nothing at all, "No projects yet." and a hint to run `iter init`. It was the home page before task 358; first in the nav. Plan and checks: `doc/web_homepage.md`.

## `/org/{id}` Organization (`?tab=tasks`)
- Header: crumb `Projects`, name. Tabs Tasks, Projects, Notes, Report, Info, Settings; the bare URL is Tasks with the default search (design/04 P2), Info is `?tab=info`.
- Info tab: description, settings (github, tmux, auto branch, branch template, default branch, github project), project list.
- Tasks tab: tasks of all its projects (task, project, status, issue; "No tasks yet." when empty); the tab shows their count. Filter bar and inline "new task" row: see "Task lists" below (the row has a project select here).
- Report tab (`?tab=report&from=&to=`): the `iter org info` report — period presets and a date form, total, contents per project, then each project's tasks and sessions.
- Edit button. Plan and checks: `doc/web_org.md`.

## `/org/{id}/edit` Organization edit (POST saves)
- Breadcrumb (organization / Edit), title "Edit organization".
- Name, description, Settings group (github, tmux, auto branch, branch template, default branch, github project), Projects checklist (a project in another organization reads "(currently in acme)"; ticking it moves it here); error box, focused, with the field it names marked invalid; Save / Cancel.
- Plan and checks: `doc/web_org_edit.md`.

## `/project/{id}` Project (`?tab=tasks`)
- Header: breadcrumb `Projects / Organization` (`Projects` alone when it has no organization), name. Tabs Tasks, Notes, Wiki, Info, Settings; the bare URL is Tasks, Info is `?tab=info`.
- Info tab: description, base path, Settings panel (github, tmux, auto branch, branch template, default branch, github project).
- Tasks tab (count on the tab): tasks (task, status, issue), filter bar, and a "+ New task…" first row that opens the New task pop-up (see "Task lists" below).
- Plan and checks: `doc/web_project.md`.

## New task pop-up (`?tab=tasks&new=task`, POST `/task/new`)
- A pop-up over an organization's or project's Tasks tab (`ui/modal`, no script; the page behind is blurred and `inert`). Project (only on an organization with two or more), name (required), description; the rest (status, tags, schedule, GitHub) takes the template and is changed on the Settings tab (design/04 P6); error box, focused, with the field it names marked invalid; Create task, and the pop-up closes by its ✕, Esc or the backdrop (no Cancel, P1). Success returns to the list with its search kept; a refusal shows the list with the pop-up, the error and what was typed. ✕, Cancel and a click on the backdrop close it. `GET /project/{id}/task/new` redirects here.

## `/project/{id}/edit` Project edit (POST saves)
- Breadcrumb (organization / project / Edit), title "Edit {name}".
- Name (required), description, base path (required, with a hint), organization select, Settings group; error box, focused, with the field it names marked invalid (name, base path; a taken name reads "A project with this name already exists."); Save / Cancel.
- Plan and checks: `doc/web_project_edit.md`.

## `/task/{id}` Task
- Header: breadcrumb `Projects / Organization / Project` (organization only when there is one), name.
- Left: description, then Sessions table (start, end or "ongoing", duration, note; "No sessions yet." when empty). Right: Details panel (status, GitHub issue, branch prefix, start, duration, tags as colored chips with readable text).
- Plan and checks: `doc/web_task.md`.

## `/task/{id}/edit` Task edit (POST saves)
- Breadcrumb (organization / project / task / Edit), title "Edit {name}".
- The same fields as New task: name (required), description, status, tags, Schedule (Start, Duration), GitHub (GitHub issue, branch prefix), with hints; error box, focused, with the field it names marked invalid (a taken name reads "A task with this name already exists in this project."); typed values kept after a refusal; Save / Cancel (back to the task).
- Plan and checks: `doc/web_task_edit.md`.

## `/boards` Boards
- Header: `h1` "Boards" (no line above it), a lede. One card per board (name linked to the board, first line of its description, its projects with their paths, "No projects yet." when none), in Home's card grid; with no boards, a hint to run `iter board new`.
- The top bar's Boards link is highlighted on every board page. Shared for pages 9-12: `board_url` helpers (`url.rs`), the board header (crumb `Boards`) with the tabs Agenda / Matrix / Retrospective / Info / Settings (`parts/board_header.rs`, used by the agenda), `load::board_of`.
- Plan and checks: `doc/web_boards.md`.

## `/board/{id}` Board: agenda (`?date=`)
- Header: breadcrumb `Boards`, board name, tabs Agenda / Matrix / Retrospective / Info / Settings.
- Day on the left (heading with the date, previous / Today / next links, 24 hour slots, a now line on today; the day title opens a date picker); lists "Overdue" (open tasks that started before today, with their date; first, when there are any), then "Important, not scheduled" and "Not important, not scheduled" on the right, the column hideable with a toggle remembered in `localStorage`. Tasks starting after today are not shown.
- Cards (shared with the matrix): title, colored priority edge (the flags are hidden text, no chips), no tags, duration or time; 15rem wide, several per hour row; status pill for work in progress; Schedule / Move link, hover-only on big screens. No underline on card text; `.tcard:focus{outline:none}` so the border shows after Cancel.
- Drag a card to an hour or back to a list (`board.js` posts to `/board/{id}/schedule`); without a mouse, Schedule / Move opens a pick mode (`?pick=`) drawing a big dashed "Schedule here" slot per hour, plus Unschedule.
- A done task scheduled on the day stays in its hour as history (task 152, design/04 P16): a translucent `tcard-done` card that says Done, with no drag, no Schedule / Move link and no pick; the side lists, their counts and the matrix leave done tasks out.
- Plan and checks: `doc/web_board_agenda.md`.

## `/board/{id}/retrospective` Board: retrospective (`?from=`, POST saves the comment)
- Header as on the agenda, tab Retrospective between Matrix and Info (task 152).
- A two-week period (14 days from a Monday, counted from Monday 2024-01-01; `from` snaps to its period, none or a bad one is this period) with previous / This period / next links; a summary line (count per verdict, planned and recorded time, the board's grace); a table of the board's tasks scheduled or done in the period: scheduled start–end or "Not scheduled", done at or "Not done", the offset from the scheduled end ("01:10 late", "00:35 early"), the verdict (On time, Late, Not done, Pending, Unplanned; "Done, time unknown" for a task done before iter recorded when), planned and recorded time (sessions clipped to the period).
- The verdict uses the board's grace, chosen on its Settings form: by the scheduled end, 15 minutes, 1 hour, or the end of the scheduled day (default). A comment per board and period (`retrospectives` table), saved by a `form_shell`; saved empty it is removed.

## `/board/{id}/matrix` Board: Eisenhower matrix
- Header: breadcrumb `Boards`, board name, tabs Agenda / Matrix / Retrospective / Info / Settings.
- Four numbered quadrants on the left (1 Important, urgent; 2 Important, not urgent; 3 Not important, urgent; 4 Not important, not urgent), each headed by its number, that label and its task count (a quiet label like the breadcrumb: the `<h2>` takes the shared `.label` recipe, small, uppercase, tracked and muted; the number in its circle and the count pill stay `--t-small` mono, task 448) and a top edge in the priority colors; "Unplaced" list on the right (below, with the skip link "Skip to unplaced tasks", when narrow). Cards as on the agenda (chips only in Unplaced).
- Drag a card to a quadrant or back to Unplaced (`board.js` posts to `/board/{id}/matrix`, flags follow the quadrant); without a mouse, Place / Move opens a pick mode (`?pick=`) with "Place here" / "Move here" per quadrant (a placed task is moved, as on the agenda) and Unplace; a form post is answered with a redirect back to the card (`?moved=<task>`), and that page hands the toasts "Moved X to Important, not urgent" (drag too): a blue toast, no banner in the board. The agenda says the same ("Moved X to Tue 29 Sep, 10:00"). A failed drop is a red toast.
- Plan and checks: `doc/web_board_matrix.md`.

## `/board/{id}/info` Board: info
- Header as on the agenda: breadcrumb `Boards / Info`, board name, Edit button, tabs. The description, then a Projects section with the project count (`projects_section`, shared with the Org Info tab: name link and path, wrapping when long; "No projects yet." when none), in one readable column (`info_body`). The list has a search box and a "+ New project…" first row (see "Project lists" below).
- Plan and checks: `doc/web_board_info.md`.

## `/board/{id}/edit` Board edit (POST saves)
- Breadcrumb `Boards / board / Edit`, title "Edit board".
- Name (required), description, Projects checklist (fieldset; a project on another board reads "app (currently in work)" and ticking it moves it here; "No projects yet." when there are none); a "Retrospective grace" select (task 152: none, 15m, 1h, day; the board keeps its own when the field is absent); error box, focused, with the field it names marked invalid (duplicate name: "A board with this name already exists."); typed values and ticks kept after a refusal; Save / Cancel (both to the board's Info page). The board row and its projects are saved in one transaction (`Db::save_group`, also used by Org edit and the CLI).
- Plan and checks: `doc/web_board_edit.md`.

## Messages
- Empty lists say "No X yet." (projects, tasks, sessions, boards, agents), a search "No X match.", a period or place "No X in this Y." (design/04 P9): a matrix quadrant "No tasks in this quadrant.", the Unplaced list "No unplaced tasks.", the agenda lists "No important tasks." / "No urgent tasks." / "No other tasks.", the org report "No sessions in this period.".
- A refused form reads as capitalised sentences with a period ("Start time '2026-9' is not valid. Use year-month-day hours:minutes, such as 2026-09-29 14:30."). The web layer maps the messages (`FormError::new`, `sentence`); the CLI keeps its own wording, except the start time and duration, whose hints and errors come from `iter_core::models` (`start_time_hint`, `start_time_error`, ...) for the form, the agenda drop and the editor buffer alike. A form error names its field by `IterError::InvalidField`, never by its words. Hints end "Leave empty for none." unless the meaning differs (branch prefix).

## Notifications (toasts)
- Every frame has a top-right toast region (`ui/toast.rs`, `toast.js`, `toast.css`): a blue toast says a success, a red one an error, and each goes after the configured seconds (paused while hovered or focused; a close button ends it early). Set in `iter.yaml` as `notifications: { enabled: true, seconds: 5 }` or on `/settings` ("Notifications", "Seconds shown", 1-60). The fill is translucent (85%, with a light backdrop blur) and the border a solid 1px line of the fill's color; the alpha keeps the text at 4.5:1 over a white and a black page in both themes. Turned off (`data-enabled="false"` on the region), a success is not shown but still said to a screen reader (its text in a visually hidden `.sr` node of the live region), and an error still shows as a red toast: a failed action that says nothing is a bug. The region and `toast.js` are in every frame either way. Transient feedback (a move, a save, a failed drop) is never an inline banner; a form's own error box, the pick bar and other states stay in the page.
- Where the messages come from: one router layer (`layers/flash.rs`) sets a short-lived flash cookie (`iter_flash`, `ok:` or `error:` and the text, percent-encoded; `Path=/; Max-Age=60; SameSite=Strict`, readable by script) on every POST answered with a 303, with the route's message ("Task saved.", "Run started."; "Saved." for any other), whatever the setting; a board move (`/board/{id}/matrix`, `/board/{id}/schedule`) gets none, as the page it lands on says the move itself (`data-say` on the region, raised by `toast.js` after load). With the toasts on, a POST refused with a 400 or 500 by a form (`Sec-Fetch-Mode: navigate`) goes back with a 303 to the page it came from, only when the `Referer` is a page of this server, with the refusal as an error toast (a 500 says "Something went wrong; see the terminal."); without such a `Referer`, and for a script's `fetch`, the status is kept. A form re-rendered with a `FormError` shows the message as a red toast too; the inline error box stays and is the one announced. `toast.js` reads and deletes the cookie, and exposes `window.iterToast(kind, text)` and `iterToast.next(kind, text)` (a toast for the next page): the board's failed drop raises a red one.

## Search palette

`/` or the bar's Search button: see `doc/web_search.md`. `GET /search?q=` returns the ranked pages as JSON.

## Routes
GET `/` (the chat), `/chat/{YYYY-MM-DD}`, `/projects`, `/voice` (303 to `/`, with or without `?before=`), `/voice/history`, `/voice/heard` (`{"text"}`: the running listen's draft of what the user is saying, `<transcripts>/listen.heard`, task 357), `/voice/now` (its `activity` is `ingesting` while a closing wiki ingest holds `<transcripts>/ingest.pid`, also after `iter listen` stopped), `/org/{id}` (`?tab=info|tasks|report&from=&to=`), `/org/{id}/edit`, `/project/{id}` (`?tab=`), `/project/{id}/edit`, `/project/{id}/task/new` (redirects to the pop-up), `/task/{id}`, `/task/{id}/edit`, `/boards`, `/board/{id}` (`?date=&pick=`), `/board/{id}/matrix` (`?pick=`), `/board/{id}/info`, `/board/{id}/edit`, `/settings` (`?saved=1`: the inline notice, only with toasts off). POST to the four edit pages and `/settings` (save), `/board/{id}/schedule` and `/board/{id}/matrix` (drops), `/task/new`, `/org/{id}/project/quick`, `/board/{id}/project/quick` (the New task / New project pop-ups), `/voice/send` (a typed turn; a form's navigation comes back to `/`) and `/voice/listen/start|stop|pause|resume`. A pop-up opens with `?new=task` (Tasks tab) or `?new=project` (Info; with `name` and `base_path` when the folder browser sends them back). A missing id is a 404 and a bad id a 400, both as a page built like the others (GET and HEAD); a URL no route matches keeps topcoat's bare 404.

## Assets
- `/style.css` (`base.css` tokens plus every component sheet, `ui/*.css`, and `org.css`, the report tab's rules), `/board.js` (drag and drop on the two board pages), `/toast.js` (the toasts, on every page while they are on), `/org.js` (the report's date auto-apply and copy button), `/voice.js` (the AI button and bottom chat, every page; the chat page's band and live conversation), `/chat.js` (the chat page's tick index). Each is compiled in and served with an ETag (a hash of its text) and `Cache-Control: no-cache`: the browser revalidates and gets a 304 with no body.

## Update: the footer

Every page ends with a large footer (`ui/site_footer.rs`, loaded by `parts/footer.rs`, added by `parts::site_frame` to `frame`'s footer slot and written after `.page`, left out on the chat page): the wordmark, then columns for the organizations with their projects, the boards, the projects in no organization (only when there are some), a Settings column linking to `/settings` and About (GitHub link, version). Its root is `<footer class="site-foot">` (it sits outside frame's `.page`), with `content-visibility:auto`. It costs three queries (`grouped::<Organization>` and the boards); if they fail the footer is left out. The 400/404 pages (`pages/site/error_page.rs`) render the frame and this footer too (design/04 P15), and non-page routes (`/style.css`, `/board.js`) are not pages, so they have no document around them.

### Task lists (filter bar and quick add)

Org and project Tasks tabs share `ui/filter_bar` and `front/query.rs` (`TaskQuery`, in the core). The query (`?q=`) is space-separated terms: `is:open` (what the links into a list carry; no `q`, or an empty box, is no filter, and a query with no `is:` term matches every status), `is:done|wip|queue|all`, `tag:name`, `project:name`, `#id`, and free text matched against the task name; a leading `-` negates a term. The syntax is a "?" beside Filter: hover shows it, a click keeps it until a click elsewhere. The first table row ("+ New task…", the whole row is the link) opens the New task pop-up, posting to `POST /task/new` (org lists add a project select; project lists send `project` hidden). The response redirects back to the same list with `q` kept.

### Project lists (Org and Board Info)

The project list has a search box and a "+ New project…" first row that opens the New project pop-up (name, description, base path, settings): `POST /org/{id}/project/quick` (project joins the organization) and `POST /board/{id}/project/quick` (a board's project has no organization and is assigned to the board). The path is typed or picked with Choose, which opens the system folder picker from the server (`POST /folders/pick`, `pages/site/folder_picker.rs`: osascript on macOS, zenity elsewhere) and shows the pop-up again with the folder; where there is no picker the field stays a plain text box.

### Settings page (`/settings`, `pages/site/settings.rs`)

In the nav bar and the footer. A plain form for the config file's defaults: editor, pause gap (minutes), status of a new task, and the project defaults (`settings_fields`, the same controls as the organization and project forms). Validation: editor and default branch not empty, pause gap a whole number >= 0, status one of the three; a refusal shows the form again with the typed values and the error on its field. A save reads the file (`Config::load`), applies the form, writes every key with `Config::save` (comments are not kept; the database path is written back as read), replaces the running config (`config::replace`, so the server follows it at once) and redirects to `/settings?saved=1`. `Config`, `TaskDefaults` and `Settings` derive `Serialize` for this.
