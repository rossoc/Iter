# Iter

A CLI for tracking time across **projects** and **tasks**, with optional
tmux + GitHub integration.

- An **organization** is a group of projects that share defaults. It has no
  base_path of its own -- it isn't a place on disk, just a roster and the
  settings (`github`, `tmux`, `auto_branch`, `branch_template`,
  `default_branch`, `github_project`) that new
  projects in it start from. Belonging to one is optional: a project without
  an organization behaves exactly as it always has.
- A **project** is a base directory of work (optionally a git/GitHub repo).
- A **task** is a unit of work under a project, with a status
  (`queue` / `wip` / `done`), a `branch_prefix` for the branch its session
  gets, and, optionally, a linked GitHub issue. Every task has an id, like a
  GitHub issue, and titles may repeat (see [Task ids](#task-ids)).
- `iter session new` on a task creates a **session-config**: a tmux session
  (named `<project>/<id> <title>`) and, if the project is git-backed, a dedicated
  git worktree + branch for it -- so working two tasks of the same project
  at once never means one stomps on the other's checkout.
- Every stretch of work is a **session**: a start/end pair (plus an optional
  note) against the *task*, started/stopped via `iter session
  start`/`iter session stop` (manually) or by attaching/detaching from the
  tmux session (automatically). Sessions are what get reported on, not
  session-configs -- so if you work two tasks of the same project in
  parallel, `project info` reports the union of their time, not double the
  time.

## Usage

```sh
# creating projects  (--organization/-o is optional on all of these)
iter init                           # cwd becomes base_path; opens in nvim to name it
iter new some/path                  # base_path=that path, opened in nvim; the folder is made on save
iter clone myproj-template new-app  # copies myproj-template's fields + files (not .git/tasks/sessions)
iter clone git@github.com:me/repo   # or a git/GitHub URL (or local repo path) if no such project exists
iter init -o acme                   # ...and start from organization `acme`'s defaults

# organizations  (alias: `iter org`)
iter organization new               # opens a blank organization in nvim; save & quit to create it
iter organization edit acme
iter organization delete acme       # deletes only the grouping; its projects are kept
iter organization info acme         # what the whole organization spent that day, per project and per task
iter organization list
iter organization key acme          # set the time platform's API key (read from stdin; --clear removes it)
iter organization push acme         # push today's worklog to the time platform (--date, --from/--to, --dry-run, --force)

# boards
iter board new                      # opens a blank board in nvim; save & quit to create it
iter board edit work
iter board delete work              # deletes only the board; its projects are kept, unbound
iter board info work                # description, the projects bound to it, and the agenda of their open tasks
iter board list

# projects
iter project new [-o acme] [-b work] # opens a blank project in nvim; save & quit to create it
iter project edit myproj [-o acme] [-b work | --no-board]
                                    # same, pre-filled; -o moves it into that organization, -b binds it to a board
iter project delete myproj
iter project info myproj [--date d] # name, description, time spent that day (union of all its tasks)
iter project list
iter project                        # same as `project list`

# every info command takes --format/-f and the same period flags
iter task info myproj/mytask -f yaml    # YAML instead of the default markdown report
iter org info acme --from 2026-09-01    # an interval (up to today) instead of a single day

# tasks
iter task new [myproj] [--issue 42]   # opens a blank (or issue-prefilled) task in nvim
                                    # front matter also takes urgency/importance (true|false),
                                    # start_time (yyyy-mm-dd hh:mm) and duration (hh:mm)
iter task new myproj --name "Retry per route" [--description "..."] [--tag bug]... [--status wip]
                                    # no editor: made at once, its label printed (a piped stdin
                                    # is the description); a tag that does not exist is made;
                                    # also --description-file, --start-time, --duration,
                                    # --branch-prefix; a title the project has is refused
                                    # (naming that task) unless --duplicate
iter task edit myproj/mytask
iter task edit myproj/mytask --tag bug --untag idea   # only the tags change, no editor
iter task edit '#42' --status wip --duration 1:30     # only the fields given change, no editor
                                    # (--name, -d, --description-file, --status, --start-time,
                                    # --duration, --branch-prefix, --issue; `none` clears the
                                    # optional ones)
iter task edit '#42' --print > buffer.md              # the buffer the editor would open
iter task edit '#42' --from-file - < buffer.md        # ...changed, and saved without the editor
                                    # (task/project/org new and edit take --from-file, their
                                    # edit --print; a usage error exits 1, no change 2)
iter task delete myproj/mytask
iter task info myproj/mytask [--date d]
iter task list [--project myproj] [--status wip]
iter task list --status queue -F 'local:#S'   # one line per task in your format: #S the label
                                    # (myproj/mytask #42, which any TASK takes), #I id,
                                    # #P project, #T title, ## a '#'; for a picker script
iter task                           # every unfinished task (queue + wip), across all projects
iter task done myproj/mytask        # closes any open session, tears down its session-config, marks done
iter task done myproj/mytask --save # ...merging the work onto default_branch first
iter task done myproj/mytask --pick 1a2b3c 4d5e6f  # ...or landing only those commits of its branch
iter task done myproj/mytask --keep # done, but the tmux session, worktree and branch stay
                                    # (combines with --save or --pick)
iter task weekday myproj/mytask     # average hours per weekday
iter task pull myproj               # issues -> tasks (and issue state -> task status)
iter task push myproj               # tasks -> issues (and task status -> issue state)
iter task push myproj --task mytask --body   # ...just that task, description included
iter task prompt [myproj/mytask] -i complete  # the orchestrator prompt (see "Letting Claude lead a task")
iter task solve -i test --subagent  # record a subagent's run, print the line that fetches its prompt
iter task runs --close 3 --status done -m "report"   # ...and close it

# notes: one a day; the ingest sorts its ideas into wiki pages and tasks
iter note                           # opens today's note (made if missing) in the editor
iter note today --print             # prints its path instead (as it does through a pipe or
                                    # inside a task, where ITER_TASK is set)
iter wiki ingest                    # folds the notes into the wiki; a bug or new work becomes a
                                    # task (iter task new ... --tag bug|idea)

# sessions (tmux + git worktree/branch, and time tracking)
iter session new myproj/mytask [-b custom-branch] [--no-branch]
iter session new -d myproj/mytask   # made but not attached; stdout is only the tmux name

# a picker (like a tmux sessionizer): pick a queued task, open it as a session
#   t=$(iter task list --status queue -F '#S' | fzf) &&
#   name=$(iter session new -d "$t") && tmux switch-client -t "=$name"
iter session elapse                  # time spent so far in the tmux session you're in

# manual time tracking (for tmux-disabled projects, or outside a session)
iter session start myproj/mytask
iter session stop myproj/mytask -m "note about what got done"

# GitHub
iter comment myproj/mytask -m "progress note"   # posts to the task's linked issue via `gh`

# tmux status
iter t                              # prints the task for the tmux session you're in
```

## Task ids

Every task has an id, unique across all projects and shown after its title:
`web/login #42`. `iter task list`, `task info`, shell completion, the web
boards and the tmux session name all carry it. Two tasks of one project may
have the same title.

A task is named by any of:

- `42` or `#42` -- the id, which always works (an unquoted `#` starts a shell
  comment, so write `'#42'` or just `42`);
- `web/login` -- the project and the title, which works while the title is
  unique in the project. When it is not, the command fails with
  `2 tasks in 'web' are titled 'login': #42, #57 -- name one by its id` and
  does nothing;
- `web/login #42` -- the label as printed, so a pasted line works. The id wins:
  after a rename `web/old title #42` still acts on task 42.

Completion offers `web/login` for a unique title and the bare id, with
`web/login #42` as its help text, for a repeated one. A title that itself ends
in ` #<digits>` (`fix #12`) is reached by its id.

Upgrading from a database made before task ids copies it to `iter.db.before-v7`
first, then rebuilds the `tasks` table without the unique title; no task, tag,
session-config or session is lost. Tmux sessions, branches and worktrees that
already exist keep their names.

## Reports

`organization info`, `project info` and `task info` are the same report at
three depths -- organization to project to task to session -- and all three
take the same two knobs.

**Which days.** Either `--date <YYYY-MM-DD>` for a single day (the default,
today), or `--from`/`--to` for an interval; one formulation or the other,
never both. Each end of the interval is optional: `--from` alone runs up to
today, `--to` alone reaches back over every session there is.

**How it's printed.** `--format`/`-f` is `text` (the default), `yaml`, or `worklog` (one line per task worked on in the period: `Completed <task>` when it is done, `Worked on <task>` otherwise; for organization and project reports).

`text` is markdown: a YAML front matter block of the settings and totals,
then the description and the breakdown as the body -- the same shape the
nvim editor opens a project or task in, so a report reads like the thing it
reports on (and, saved to a `.md` file, is highlighted and linted as one).

```sh
$ iter organization info acme --date 2026-09-07
---
name: acme
date: 2026-09-07
total_hours: 4.5
total_hhmm: 04:25
settings:
  github: false
  tmux: true
  auto_branch: true
  branch_template: feat/{task}
  default_branch: main
---

# acme

2026-09-07 -- 04:25 (4.5 h)

Everything 4BC works on.

| Project | Time  |
|---------|-------|
| Iter    | 04:25 |

## Iter

04:25 (4.5 h)

The time tracker itself.

| Task  | Status           | Time  |
|-------|------------------|-------|
| Doc   | work in progress | 03:45 |
| fixes | queued           | 00:40 |

### Doc -- work in progress

03:45 (4.0 h)

Write the README section on formats.

- wrote the format docs
- shipped it

| Start | End   | Duration | Message               |
|-------|-------|----------|-----------------------|
| 09:00 | 11:15 | 02:15    | wrote the format docs |
| 13:00 | 14:30 | 01:30    | shipped it            |
```

`project info` is that same document one level down (`# project`,
`## task`), and `task info` one level down again -- just the task, its
description and its session table.

An open session shows no `End` and is marked `(ongoing)`; its duration runs
to now. Over an interval every session table grows a `Date` column.

`-f yaml` prints the identical data as plain YAML -- the front matter fields
flat at the top, then the same tree nested under `projects:` / `tasks:` /
`sessions:` -- for piping somewhere else. (`weekday` prints YAML too, and
has no `--format` of its own.)

A project or task with no session in the period is left out of the report
entirely; `organization list` / `project list` / `task list` are the place
for a plain roster of what exists.

**Totals are unions, not sums.** A project's time is the union of its tasks'
sessions and an organization's is the union of its projects', so working two
things in parallel -- or hopping between them -- is counted once. That's why
a parent's total can be less than its children's totals added up.

## Tasks and GitHub issues

A task's `github_issue` is the number of the issue it tracks in its
project's repo. `iter task new --issue 42` links one by hand, one task at a
time; `iter task pull` / `iter task push` do it for a whole project at once.
Both need the project to have `github: true` and its `base_path` to really
be a repo -- like `iter comment`, they run `gh` from `base_path`, so `gh`
infers the repo from its git remote and `iter` never stores an "owner/repo"
string itself.

**Each side owns one end.** `iter task pull` can create a *task* but never
touches an issue; `iter task push` can create or close/reopen an *issue* but
never changes a task's status. So running one after the other settles,
rather than the two of them arguing over the same task. Descriptions are the
one thing that can cross either way, and only when `--body` says so.

Both take the same two narrowing flags:

- `--task <task>` -- the title or the id of just that one task, rather than every task in the
  project. On a pull that's the single issue it tracks, so a pull scoped
  this way can only update that task; on a push it's the one task sent up.
- `--body` -- also copy the description across, in whatever direction you
  ran. Without it, descriptions only ever fill in a task or an issue being
  *created*.

```sh
iter task pull myproj    # for each issue in the repo, open and closed alike
```

- An issue nothing tracks becomes a new task: the issue's title as its name,
  its body as its description, `branch_prefix` from the project's
  `branch_template`, and its number stored.
- An issue a task already tracks hands over its state: **closed** marks the
  task `done`, and **reopened** sends a `done` task back to `queue` -- which
  is the status `iter session new` takes, so a reopened issue can be picked
  up again. An open issue leaves a `queue`/`wip` task where it is: both
  read as "open" to GitHub, and the local one says more.
- An issue whose title matches exactly one task that tracks *no* issue links
  the two rather than creating a second task -- the same work, entered on
  both sides separately. Any other issue of an already used title becomes a
  new task of its own, since titles may repeat.
- With `--body`, a tracked task's description is overwritten with the
  issue's body when the two differ.

```sh
iter task push myproj    # for each task in the project
```

- A task tracking no issue gets one opened, titled with its title and bodied
  with its description, and the new number is stored on the task.
- A task that tracks an issue has that issue closed or reopened to match:
  `done` closes it, `queue` and `wip` both leave it (or put it back) open.
  A `done` task's brand-new issue is opened and then closed, since there's
  no way to create a closed one.
- A task naming an issue the repo hasn't got -- deleted, transferred, or a
  pull request -- is reported and skipped: opening a second issue would only
  orphan the link it already has.
- With `--body`, a tracked issue's body is overwritten with the task's
  description when the two differ.

Titles are never rewritten in either direction. The issue *number* is the
identity, so renaming a task or retitling an issue changes nothing about
which is which.

### Signing off

Whenever a push closes an issue -- a `done` task's brand-new one, or one
going open -> closed -- you are added to that issue's assignees first, so a
closed issue always says who called it done. It's `--add-assignee`, so
anyone already assigned stays, and nothing is ever unassigned, including
when an issue is reopened. Nothing is assigned on an issue that stays open.

Assigning needs push access to the repo. If it fails, the push says so and
closes the issue anyway -- keeping a task and its issue in agreement matters
more than the signature.

### Filing new issues under a GitHub Project

A project's `github_project` is the title of a GitHub Project (the board --
nothing to do with an `iter` project) that newly opened issues are filed
under. Blank, the default, files them nowhere.

```sh
iter project edit myproj
```
```yaml
---
name: myproj
base_path: /home/me/code/myproj
github: true
github_project: Roadmap
---
```

Like the other GitHub settings it can be defaulted per organization: set
`github_project` on the organization and every project created in it starts
from that (see [Organizations](#organizations) -- editing the organization
later doesn't reach back into projects already created).

The name is handed straight to `gh issue create --project` and never checked
here. `gh` resolves the title against the repo owner's boards and refuses to
create the issue if there's no such board, so a name that doesn't resolve
costs you a failed push rather than issues filed in the wrong place -- and
nothing is created in the meantime. It only applies to issues `push`
*creates*; an issue that already exists is never moved between boards.

Reaching Projects at all needs a token that can: `gh auth refresh -s project`
on a classic login, or the Projects permission granted explicitly on a
fine-grained token. Without it `gh` reports `Resource not accessible by
personal access token` and the push fails.

## Organizations

An organization holds two things: the list of projects that belong to it,
and the defaults those projects start from.

**Defaults flow downstream, once.** `--organization` on `iter init`/`new`/
`project new` seeds the blank template with the organization's `github`,
`tmux`, `auto_branch`, `branch_template`, `default_branch` and
`github_project` before nvim opens, so you can
still change any of them before saving. They're a starting point, not a
constraint: editing the organization later doesn't reach back into projects
already created. Two exceptions, both because a fact beats a default:
`init`/`new` set `github` from whether the directory really is a git repo,
and `clone`ing a repo forces it true.

`iter clone <existing-project>` is the odd one out: cloning a project means
keeping *that project's* settings, so `-o` there only sets which
organization the copy belongs to.

**Membership is optional and reversible.** Projects created before
organizations existed simply have none, and keep working unchanged; `iter
project edit myproj -o acme` moves one in. Deleting an organization deletes
only the grouping -- every project, task and session survives, and the
projects go back to belonging to none.

**Pushing hours to a time platform.** Set `platform_url` (and, optionally,
`platform_project` and `platform_activity`; the project defaults to the
organization's name) with `iter org edit`, and the API key with
`iter org key` (kept in the macOS keychain; `ITER_PLATFORM_KEY` overrides it
for one run). The platform is a small JSON API behind that URL, every call with
`Authorization: Bearer <key>`:

- `GET <url>/projects` -> `{"projects": [{"id", "name"}]}`; `GET <url>/projects/<project-id>/activities` -> `{"activities": [{"id", "name"}]}`. They feed the suggestions in the organization's settings and in the Share pop-up, and iter turns the project and activity you give (a name, case ignored, or an id) into ids before sending;
- `GET <url>/time-entries?from=yyyy-mm-dd&to=yyyy-mm-dd[&page=n]` -> `{"entries": [{"date", "time", "note", "project", "activity"}], "has_more"}`, both days included, `time` in minutes; the pages are followed;
- `POST <url>/time-entries` with `{"entries": [{"project", "activity", "date", "time", "note"}]}` (ids; `time` in minutes; one entry per day) -> `{"results": [{"day", "status": "ok" | "conflict", "message"}]}`.

`iter org push` sends one entry per day of the period (today unless `--date`
or `--from`/`--to`). A day the platform already has an entry for is a
conflict: it is shown in red and not pushed, and the other days still go
through, so pushing the same day twice does not fail everything. An identical
second push is refused unless `--force`. Tasks that are done, in a project with
`github`, get their linked issue closed (if open) and a comment with their
line, once their day was accepted. `--dry-run` prints what would happen
(asking the platform what it holds, if there is a key) and sends nothing. The
web Report tab's *Share* button opens a pop-up (copy or push, with the project and activity suggested by the platform) and does the same for the period it shows.

## Boards

A board is a calendar that holds projects. It has a name and a description,
and nothing else: its granularity -- one board per project, per organization,
per person -- is simply which projects you bind to it, and any project in the
database can go on any board.

`iter project new -b work` or `iter project edit myproj -b work` binds a
project; `iter project edit myproj --no-board` unbinds it. A project is on at
most one board, and binding is optional. Deleting a board deletes only the
board: every project survives, unbound.

## How a project gets created

Three ways to get from nothing to a registered project, all ending the same
way: base_path is filled in, then nvim opens for you to name it (and set
anything else) before it's saved to the database.

A project always ends up with a non-empty, absolute base_path: blank it in
the editor and nothing is created, and a relative one you type there is
resolved against the directory you ran the command from -- a project whose
base_path is relative would mean a different folder from everywhere `iter`
is run later.

- `iter init` -- for a folder you're already in: base_path is the current
  directory. Nothing is created on disk.
- `iter new <path>` -- for starting completely fresh: `<path>` becomes
  base_path and is created (like `mkdir -p`) when you save. Nothing is
  created before that, so quitting nvim without saving leaves no folder
  behind -- and if you change base_path while editing, it's the path you
  changed it to that gets created.
- `iter clone <source>` -- for templating off something that already
  exists:
  - If `<source>` is the name of an existing project, its fields (including
    its name -- you'll need to change that before saving) are pre-filled
    into the editor, and on save its files are copied into the new
    base_path you typed in, `.git` excluded. The source project's tasks and
    sessions are never touched.
  - Otherwise `<source>` is treated as a git remote URL or a local repo
    path, and cloned into the base_path you typed in via a plain `git
    clone <source> <base_path>` -- exactly like running `git clone`
    yourself.

`github`/`tmux`/`auto_branch`/`branch_template`/`default_branch`/`github_project` all default the same as
`project new` for `init`/`new` (`github` pre-set to `true` if the resulting
directory already looks like a git repo), and are carried over as-is from
the source project for a local `clone`.

## Branch names

A project's `branch_template` (default `feat/{task}`) is only a *default*:
its fixed part is copied into each new task's own `branch_prefix` field
when the task is created, so it's sitting right there in the editor to
change per task. `iter session new` branches from that prefix plus the
task's id and slugified title -- `hotfix/` + `Fix Login Bug` (task 42) gives
`hotfix/42-fix-login-bug`. The id keeps the branch unique when titles repeat;
a title with no letter or digit leaves `task-42`. A task whose `branch_prefix` is empty (including
every task created before the field existed) falls back to the project's
`branch_template`.

## How a session works

`iter session new <project>/<task>`:
1. If the project has `github: true` and `auto_branch: true` (and
   `--no-branch` wasn't passed), creates a new git worktree at
   `<base_path>/.iter-worktrees/<task-slug>` (`<id>-<title slug>`) on a new
   branch named `<the task's branch_prefix><task-slug>` (override the whole name with
   `-b/--branch`).
2. If the project has `tmux: true`, creates a tmux session named
   `<project>/<id> <title>` (`web/42 login`), `cd`'d into that worktree (or the project's
   `base_path` if there's no worktree), installs three global tmux hooks
   (idempotent, installed once) -- `client-session-changed`,
   `client-detached`, `session-closed` -- and attaches you to it (switching
   the current client, if you're already inside tmux).
   The session gets the windows of `session.windows` in the config file: by
   default a shell, and a window `claude` running `claude`, into which the
   prompt of `iter task prompt -i complete` is pasted, unsent, once Claude
   has started. The paste is done by a detached `iter internal paste`, so
   attaching doesn't wait for it; it gives up after 15 seconds if the
   window's program never starts.

Entering that tmux session starts a session for the task, and leaving it
ends one. `client-session-changed` covers both halves of the common case:
it fires on a plain attach and on `switch-client`, so moving from one task
straight to another stops the first and starts the second. `client-detached`
catches the client going away for any reason -- including the terminal
being killed outright, not just a clean detach -- and `session-closed` is
the backstop for the tmux session being destroyed while still attached.

A tmux session can have more than one client on it (a second terminal, or
someone pairing), and each of them detaches separately, so only the *last*
one out stops the clock: a detach that leaves somebody else attached
changes nothing. If you drive the detach from your own `tmux.conf` hook
rather than the ones `iter` installs -- calling `iter session stop`
directly, say -- that's an explicit stop and it stops the session whoever
else is attached.
`iter session elapse` reports time on the open session. If a project has
`tmux: false`, no tmux session is created at all -- use `iter session
start`/`iter session stop` to track work on it manually instead.

Each hook is told which session it fired for by a format variable, and
which variable is correct **differs per event** -- `#{session_name}` for
the client hooks, `#{hook_session_name}` for `session-closed`, where
`#{session_name}` would name a different session entirely. Getting it wrong
is silent: the hook still runs, it just names no session `iter` knows and
does nothing. `tmux::HOOKS` has the measurements, and there are tests
pinning each one.

**Detach messages.** Before detaching, anything can leave a note in the
tmux session option `@iter_detach_message`; the `client-detached` hook
takes it off again and stores it on the session it closes, the same as
`iter session stop -m`. That's what a `tmux.conf` binding like this hangs
off:

```tmux
# prompt for a message in a popup, stash it, then detach
bind D run-shell "~/bin/detach_with_message.sh '#{client_name}'"
```

**After a reboot (tmux-resurrect/continuum).** Tasks are tied to tmux
sessions by name, and resurrect restores the names, so the restored
sessions are still the task's. What a restart loses is the hooks (they
live in the tmux server), the clock that was running (nothing closed it,
so it would count the time the machine was off), and any session newer
than resurrect's last save. `iter internal restore` puts all three back:
it recreates the missing tmux sessions in their worktree (or `base_path`),
installs the hooks, closes a clock the previous server left open at the
time of resurrect's last save (or deletes it, if there's no save after it
started), and starts the clock of a session a client is already on. Run it
after every restore:

```tmux
# above the `run '~/.tmux/plugins/tpm/tpm'` line
set -g @resurrect-hook-post-restore-all '~/.cargo/bin/iter internal restore'
```

Name a binary whose path survives a rebuild (`cargo install` puts it in
`~/.cargo/bin`), not one under a `target/` directory, which a `cargo clean`
removes.

It's safe to run by hand too: a clock the running server opened is left
alone.

Resurrect brings a claude window back as a plain shell: claude itself is
not running. `iter internal restore` types nothing into it; it names each
such session whose worktree is still there, on stderr:

```text
note: claude is not running in '=Iter/431 Fix it:claude': `iter session say 'Iter/Fix it'` resumes it (claude --continue)
```

A session it had to start again (newer than resurrect's last save) comes
back bare, with no claude window at all; it is named too:

```text
note: 'Iter/431 Fix it' has no claude window: `iter session say 'Iter/Fix it'` creates it (claude --continue)
```

`iter session say <task> [-m <message>]` to such a session starts
`claude --continue` in that window (or opens the missing window running
it), in its worktree (the conversation comes back), waits for its input
box, and sends the `resume` instruction with the message after it. A
session whose worktree is gone is refused: the text would run in the
shell, or there is no window to send it to.

`iter task done` closes any open session, kills the tmux session (if any),
removes the worktree (if any), deletes its branch (if any), and deletes the
session-config -- the task's past sessions aren't touched, since they're
keyed by task, not session-config. A branch with commits `default_branch`
doesn't have is kept, with a warning.

`--keep` skips that teardown: the task is done (clock closed, status
flipped, notes bridged) but its tmux session, worktree, branch and
session-config stay, so you can re-specify the task, reopen it and solve it
again where it was. It combines with `--save` and `--pick`: land the work,
keep the worktree.

## Saving the work: `iter task done --save` or `--pick`

That teardown throws the branch away (`git branch -D`), which is only
comfortable if the work has landed somewhere first. `--save` is that step:

1. It merges the project's `default_branch` (`main` unless you say
   otherwise) into the task's worktree, so any conflict happens *there* --
   on the task's own branch, in the checkout you did the work in.
2. Then it merges the task's branch into `default_branch`, which after
   step 1 is a fast-forward.

Only then does the ordinary `task done` run: clock closed, status flipped,
worktree and branch removed.

A merge that stops is left exactly where git left it. Nothing is aborted or
rolled back: the conflicted files and the `MERGE_HEAD` beside them stay put,
`git status` in the worktree the error names says what's outstanding, and
the task stays `wip` with its worktree still on disk. Resolve it, commit,
and run `iter task done --save` again -- the second run finds the first
merge already done and picks up from there.

`--pick <commit>...` lands only some of the work instead: it cherry-picks
the commits you name onto `default_branch`, in `base_path`, in the branch's
own order (oldest first) whatever order you give them in. Each one has to be
a commit of the task's branch that `default_branch` doesn't have yet
(`git log --cherry-pick --right-only --no-merges main...<branch>` lists
them); anything else -- a commit already on `default_branch`, a merge commit,
an unknown sha -- is refused
before anything is picked. A pick that stops on a conflict is left as git
left it, like a merge: `git cherry-pick --continue` (or `--abort`) in
`base_path`, then run `iter task done` again, picking only what hasn't
landed yet -- a commit whose change `default_branch` already has is no
longer pickable. `--save` and `--pick` don't go together.

Two things have to be true, and both are checked before anything is merged
or picked: the task needs the branch and worktree `iter session new`
creates, and the project's `base_path` has to have `default_branch` itself
checked out -- the landing commits in whatever is checked out there, and git
would merge into a bystander branch as happily as into the right one.

The web's task Settings form offers the same choice, under **When done**,
for a task that has a worktree: keep the worktree (the default), merge its
branch, pick some of its commits (a box per commit, oldest first), or
discard it. It applies when the save sets the status to Done; a merge or
pick that is refused or stops shows as the form's error and the task stays
as it was.

## Letting Claude lead a task

`iter session new myproj/mytask` puts you in the task's worktree with a
`claude` window whose input already holds the `complete` prompt: read it,
edit it if you like, and send it. (With other `session.windows`, start
`claude` yourself and say:)

```
run `iter task prompt -i complete` and do it
```

The prompt makes Claude the orchestrator. It reads the task, writes the
sketch `plan` (Requirements, Tests, Implementation) and a short checklist
(`iter task plan`), then works in rounds of at most three: a test subagent
writes failing tests first, a develop subagent makes them pass, and a fresh
check subagent reviews the work without being told what the others did.
After each round Claude logs its decision in the sketch `rounds` and either
starts another round or writes the sketch `result`.

The agents talk through sketches (`iter note sketch list`): `plan`, `test`,
`develop`, `check`, `rounds`, `result`. Each subagent is a run of the task:
`iter task solve -i <instruction> --subagent` records it and prints one line
for Claude to hand over, which tells the subagent to fetch its prompt with
`iter task prompt '#<id>' --run <n>`, and `iter task runs --close <n> --status
done|failed|cancelled -m "<report>"` closes it with the subagent's report as
its log. So `iter task runs` and the task's Agent tab show every step. A
subagent's run has no process for iter to watch, so it is never shown
`lost`; one a session left open is closed with `--close` or Stop.

Several runs can work on one task at once, so a task can be solved in
parallel: each gets its own number, prompt and log, and those that change code
share the task's worktree, so give each its own files and its own sketch names.
`iter task done` still waits until none of them is working.

When the result is in, Claude asks what next: another round, edit the
result, commit only, or conclude. Concluding commits the work, merges the
main branch into the task branch (fixing what differs), merges the task
branch into main, has an `ingest` subagent (`iter task solve -i ingest
--subagent`) fold the task's sketches, notes and commits into the wiki, and
commits the wiki as `update: <project>/<task> - <short sha of main>`
(`iter wiki pending --accept -m ...`), so the wiki follows every change to
main. Last, it asks whether to mark the task done (with the `ingest` setting
`on_task_done`, that would ingest a second time).

`complete` is not a run itself (its `interactive: true` makes `iter task
solve -i complete` refuse it).

## Instructions: what an agent is told

An instruction is a markdown file, `instructions/<name>.md`, in the format of
an opencode agent: front matter over the prompt, whose `{{placeholders}}`
(`{{task.name}}`, `{{plan}}`, `{{worktree}}`...) are filled from the task.
None is compiled into iter: they live beside `iter.yaml` and `iter.db`, in
`~/.config/iter/instructions/`. iter ships seven in the repo's
`instructions/` folder (`plan`, `develop`, `test`, `check`, `fix`,
`complete`, `ingest`); install them by copying that folder into the config
folder:

```sh
cp -r instructions ~/.config/iter/
```

The command line names the instruction with `-i` (`--instruction`), which is
required, and any name works, not only those seven:

```sh
iter task prompt myproj/mytask -i plan
iter task solve myproj/mytask -i review --yes
```

The lookup is nearest first: the task's folder, the project's notes, the
organization's notes, then iter's config folder. A name found in none of
them is an error naming `~/.config/iter/instructions/<name>.md`. To see
which ones a task gets, and from where:

```sh
iter instruction list [--task myproj/mytask]   # name, origin (task, project, org, config), description
iter instruction show review                   # the nearest file of that name
```

Two front-matter keys of iter's own say how a run is set up (both default to
false):

```yaml
---
description: Work through the plan's development steps
worktree: true      # the run works on the code: it gets the task's branch and worktree
interactive: true   # it leads subagents from a session: printed, never run headless
---
```

`develop`, `test` and `fix` carry `worktree: true`; `complete` carries
`interactive: true`. Older run records, which said `kind: develop`, still
load and show their instruction's name.

### What a headless agent may run

Nobody can approve a command in a headless run (`iter task solve`, the
web's agents, the wiki ingest), so the agent may run only what is allowed:
iter.yaml's `agent.allowed_tools`, then the project's own `agent_commands`
(its tests and build, one command per line, each allowed with any
arguments), then what the instruction's `permission` says:

```yaml
# iter project edit myproj
agent_commands: [cargo test, cargo clippy]
```

```yaml
# instructions/review.md
---
permission:
  bash:
    "make *": allow       # Bash(make *) allowed
    "git push*": deny     # Bash(git push*) denied
  edit: deny              # Edit, Write and NotebookEdit denied
  webfetch: allow         # WebFetch allowed (deny denies it)
---
```

`bash: allow` allows every command; `bash: deny` takes every command away.
`ask` and keys iter does not know add nothing. An agent's page lists what
its run may run (Allowed) and may not (Denied).

## Browsing in the browser: `iter serve`

```sh
iter serve            # http://127.0.0.1:3000, opens your browser
iter serve --port 8080 --no-open
```

A small local web app (built on [topcoat](https://github.com/tokio-rs/topcoat))
over the same `iter.db` the CLI uses -- nothing is copied or moved, and the
CLI keeps working while it runs. The sidebar lists organizations with their
projects below (projects without an organization are listed separately).
Click an organization or project for its info; the **Info | Tasks** switch
above it shows its tasks instead -- for an organization, those of all its
projects; for a project, only its own. A task opens on its own page with its
sessions. **Edit** on any of the three opens a form and saves straight back
to the database. A task's form also sets its urgent/important flags, start
time, duration and tags (comma-separated names of existing tags).

The top bar switches between **Home** (the above) and **Board**, a list of
boards. A board opens on its **agenda** for today (`<` / `>` change the day):
on the left the unscheduled tasks -- important ones above, the rest below,
urgent first in both -- and on the right the day by the hour. Drag a task onto
an hour to schedule it (it gets an hour if it had no duration), or back to a
list on the left to unschedule it; several tasks can share an hour. The
**Eisenhower matrix** tab shows the same tasks in four quadrants -- green
important and urgent, blue important, yellow urgent, gray neither -- with the
tasks not yet placed on the left. Dropping a task on a quadrant sets its
urgent/important flags to match; dropping it back on the left only takes it
out of the matrix. Finished tasks stay on the agenda in their hour, faded and
marked Done, but leave the lists and the matrix. The **Retrospective** tab
compares, per two-week period, what was scheduled with when it was done
(on time, late, not done, unplanned), with the time recorded, and keeps a
comment per period; the board's settings choose how late still counts as on
time (by the end, 15 minutes, 1 hour, or the end of the day). The **Info** tab shows the
board's description and projects; **Edit** changes its name and description
and ticks which projects are on it (ticking one that's on another board moves
it).

## Tags

```sh
iter tag new | edit <tag> | delete <tag> | info <tag> | list
```

A tag has a name, a `#rrggbb` color and a description, and is shared by every
project and organization. `Urgent` (yellow) and `Important` (blue) exist from
the start: the board views use their colors for the two flags, so recolor
them freely but they can't be renamed or deleted.

The server listens on `127.0.0.1` only, refuses requests whose `Host` isn't
a loopback name, and refuses form submissions whose `Origin` isn't itself, so
a web page you happen to have open can't edit your data. topcoat is a
server-side framework (it does not use wasm) and needs Rust 1.98 or newer to
build; `cargo build --no-default-features` leaves it out.

## Letting an agent manage the tasks: `iter mcp`

`iter mcp` is a Model Context Protocol server on standard input and output. An
agent that connects can read projects, tasks (with their state), plans, runs,
logs and the wiki, create and tag tasks, write plans, queue, start and cancel
runs, mark a task done, and watch a scope (everything, an organization, a
board, a project or a task) for what changes, with no polling.

```
claude mcp add iter -- iter mcp
```

It is the `mcp` feature of `iter-cli`, on by default. See `doc/mcp_server.md`.

An agent without the MCP server uses the command line the same way, never the
editor: `iter task new <project> --name ...` and `iter task edit <task>
--status wip --tag urgent ...` change only the fields given (`iter task edit
<task> --print` gives the whole buffer, and `--from-file -` hands it back
changed), `-f json` answers `{id, task, name, project, status, tags, changed}`
(also when nothing changed, with `changed` empty), `--dry-run` says what would
be saved, and the exit code is 0 saved, 1 error (a usage error too; a bad
value's message starts with its flag; with `-f json` the error is `{"error",
"field"}` on stderr), 2 nothing changed.
`ITER_EDITOR` picks the editor for one call. Priority is the `urgent` and
`important` tags; starting a task is `--status wip`.

## Talking to iter: `iter listen`

```sh
cargo install --path crates/iter-cli   # voice is a default feature: the first build compiles whisper.cpp (cmake, a minute or more)
iter listen                     # talk; Ctrl-C to stop
iter listen --no-agent          # only write down what you say
iter listen --quiet             # print the replies, don't speak them
iter listen --agent-model sonnet
```

`iter listen` is the `voice` feature of `iter-cli`, on by default (it used to
need `--features voice`); the web's Talk starts it. A build without it, and
without whisper.cpp and cmake:
`cargo install --path crates/iter-cli --no-default-features --features web,mcp`.

A voice assistant over iter, for the Mac. The microphone is cut into turns and
transcribed locally by whisper **small.en** (5-bit, on Metal), with
whisper.cpp's Silero voice detector dropping what isn't speech. A turn ends
after about 1.5 s of silence: a shorter pause to think joins what came before
and after it into one request (and if you stop longer in the middle of a
sentence, the agent asks you to go on). Each turn is appended, timestamped, to
`<config dir>/transcripts/YYYY-MM-DD/HHMM.md` (`transcripts_dir` in iter.yaml
moves it), one file per conversation: a second one that starts in the same
minute is `HHMM-2.md`. Only your words go there, never the replies.

Each turn then goes to one `claude -p` session per conversation (resumed turn
after turn, `haiku` unless `--agent-model` says otherwise), told the `voice`
instruction first: install it with the others (`instructions/voice.md` into
`<config dir>/instructions/`; `iter listen` says so if it is missing). Its
answer is printed and spoken with `say`, one run per reply
so there is no pause between sentences. The agent knows iter only
through its commands, and may run only these: list tasks and their state, read
a task, its plan, notes and the wiki, create a task (it names it, reads the
name back and asks first), start a session (`iter session new`, after asking),
hand a task to the planner (`iter task solve --instruction plan`), read and
answer what a waiting task asks (`iter session last`, `iter session say`, after
reading the answer back), show you a session (`iter session open`), and write a
task note when you ask for one. It cannot mark anything done, delete, edit,
stop a session, push or overwrite a note. That does not depend on your own
Claude Code settings: the agent runs with `--permission-mode dontAsk` (what no
rule allows is refused, never asked), only the Bash, Read, Grep and Glob tools,
`--setting-sources ""` (none of your settings, hooks or allow rules apply; your
login still does), an allow list of the commands above and a deny list of every
`iter` command that closes, deletes, stops, edits or pushes, which wins over
any allow rule. When a task's agent starts waiting for you, `iter listen` says
so.

Ask it what the task wants and it reads the question out, in a sentence or
two, and talks the answer over with you. It reads your answer back and, on your
yes, sends it into the task's claude, which goes on. A permission prompt or a
menu is never answered by voice: it reads the question and the options to you,
then on your yes brings the session on screen so you choose there. The three
commands it uses are yours too:

```sh
iter session last myproj/mytask            # what its claude waits for
iter session say myproj/mytask -m "Use SQLite."   # answer it: pasted, then Enter
iter session open myproj/mytask            # show the session (switch inside tmux, else an Alacritty window)
```

What claude asked is recorded by the hooks `iter session new` installs (its
last message when it stops; the pending command, or a menu's questions and
options, when a dialog opens). `session say` sends whenever claude idles at its
input (waiting on a question, or done with its turn), only into the window
running `claude`, never while a dialog is open. When that window is back at
its shell (a reboot's restore), it starts `claude --continue` there and sends
the `resume` instruction before the message, if the worktree is still there;
otherwise it refuses. It presses Enter once the text shows, checks claude started
and presses it once more if not. With no `-m` it sends a prompt pasted into the
input box but left unsent (`iter session new --send` leaves a question saying
so when its Enter is lost twice). The hooks call
the installed `iter`, so after updating iter, open sessions record questions
only once it is reinstalled (`cargo install --path crates/iter-cli`).

It always listens, also while the agent thinks and speaks, so you can think
aloud and talk over it. No headphones needed: through loudspeakers the
microphone hears the agent too, but while it talks (and for a second after) it
stops only when the words it hears are not the ones it is saying, or hold a
stop word (stop, wait, hold, pause, quiet, enough, iter), or a word put
between its own (as whisper often reads a "stop" said over it). What the microphone
hears while the agent talks is never turned into your text: its own voice never
becomes a turn of yours, and the words you say over it only stop it. Talking
over a reply therefore stops it about a second after you begin, once your
words are heard; what you say after it fell silent is your turn. Saying only
"stop" leaves it stopped, and your next turn tells it what was cut. When you speak
while it thinks, or in the first 5 seconds of its spoken reply, it falls silent
at once, the reply is thrown away, and everything you said before and after
goes to it as one request after your next 1.5 s of quiet. When you speak later
than that, the reply stands: it stops, and is told which sentences you heard and
which not, so it can repeat the rest if it still matters. A cough or the
keyboard loses nothing: the reply goes on from the first sentence you did not
hear. A command the agent already ran stays run; it is told so, and looks
before creating a task or starting a session.

The first reply prints the line that opens the same session by hand, to see
every command it ran:

```sh
cd ~/.config/iter/transcripts && claude --resume <session id>
```

A conversation closes on Ctrl-C or after 10 minutes of silence; the next turn
starts a new file and a new session. At close the agent is asked, in the same
session, which projects the conversation was about (one more turn, a few
seconds; on Ctrl-C a line says it is closing, and a second Ctrl-C leaves at
once). The conversation is ingested into the wiki of each project it names with
`iter wiki ingest --project <p> --transcript <file>`, where the notes win over
what was said. A conversation it names no project for (a test, chit-chat), and
every conversation with `--no-agent`, starts no ingest: the command is printed
for you to run if it was worth it. That question and its answer never reach the transcript.

The first run downloads the two models into `<config dir>/models/` with `curl`
(about 190 MB). whisper small q5_1 is expected to keep `iter listen` under
about 1 GB of memory, so it fits beside the rest on an 8 GB M1. The terminal app (the one tmux runs in) needs
the microphone permission: if the microphone gives only silence, `iter listen`
says where to allow it.

## Storage

Everything lives in one SQLite file, `iter.db`, kept in `iter`'s config
directory next to the config file itself -- so the two travel together, and
pointing `$XDG_CONFIG_HOME` somewhere else moves both. `db_path` in the
config file overrides where the database goes, if you'd rather keep it
somewhere backed up or synced.

## Configuration

Optional, and optional key by key: with no config file at all -- or an empty
one -- every value below is what `iter` uses anyway. It lives at
`$XDG_CONFIG_HOME/iter/iter.yaml`, which on a machine that doesn't set that
variable means `~/.config/iter/iter.yaml` (`%APPDATA%\iter\iter.yaml` off
unix).

```yaml
# Where the SQLite file lives. Default: iter.db beside this file. A leading
# `~` is expanded; a relative path is resolved from wherever you run `iter`.
db_path: ~/.config/iter/iter.db

# Where `iter listen` writes what you said, one file per conversation
# (YYYY-MM-DD/HHMM.md). Default: transcripts/ beside this file; `~` expanded.
transcripts_dir: ~/.config/iter/transcripts

# A gap between one session's end and the next one's start of this many
# minutes or less is treated as a pause inside one stretch of work (and counted
# as work) rather than a real break
# between two -- so a quick interruption doesn't split a morning in half.
pause_gap_minutes: 17

# Opened to fill in a new/edited organization, project or task. It's handed
# one argument, the path of a temporary markdown file, and quitting it
# without saving aborts the create/edit (exit code 2). `ITER_EDITOR` in the
# environment wins over it; without this key, `$VISUAL`, then `$EDITOR`,
# then nvim.
editor: nvim

# What `iter project new` -- and `iter init`/`new`, and `iter clone` of a git
# URL -- puts in the buffer before you edit it. (Cloning an existing project
# copies that project's own settings instead.) `iter organization new` starts
# from this same block, since an organization's fields *are* the defaults its
# projects inherit.
project:
  github: false
  tmux: true
  auto_branch: true
  branch_template: feat/{task}
  # The branch `iter task done --save` (or `--pick`) lands finished work on. Worth
  # setting here if your repos all call their trunk the same thing;
  # otherwise set it per project.
  default_branch: main
  # The GitHub Project board `iter task push` files new issues under, by
  # title. Empty files them nowhere -- worth setting here only if your
  # boards are named the same across repos; otherwise set it per project.
  github_project: ''

# What `iter task new` starts a task at: queue, wip, or done.
task:
  status: queue

# The windows `iter session new` opens, in order, all in the task's worktree.
# The first comes with the session; `command` is what a window runs (the
# shell when left out); `paste` names an instruction whose prompt
# (`iter task prompt -i <paste>`) is pasted into the window once its program
# runs -- as a paste, so it waits there unsent for you to edit or send.
session:
  windows:
    - name: shell
    - name: claude
      command: claude
      paste: complete
```

These are starting points, not rules: they're written into the editor buffer
as ordinary front matter, so any of them can be changed there before you
save, and none of them touches anything that already exists. An organization
outranks them for its own projects -- being the narrower answer to the same
question -- and `github` is overruled by what's actually on disk, since
`iter init`/`new` won't call a directory a repo when it isn't one.

A key that isn't recognised is an error rather than something quietly
ignored, so a typo can't leave you with a setting you think you set.

## Requirements

- `nvim`, or whatever `$ITER_EDITOR`, `editor` in the config file, `$VISUAL`
  or `$EDITOR` names (the first set) -- used to fill in a
  new/edited organization, project or task. It opens a temporary `.md` file:
  the fields as YAML front matter at the top, the description as the
  markdown body below it -- so the editor highlights and lints it the way it
  would any other markdown file with front matter. Quitting without saving
  (or saving something that doesn't parse) aborts the create/edit.
- `tmux` -- for session support (skippable per-project via `tmux: false`).
- `git` -- for worktree/branch support (skippable per-project via
  `github: false`, or per-session via `--no-branch`).
- `gh` (GitHub CLI, already authenticated) -- for `--issue` task creation,
  `iter task pull`/`iter task push` and `iter comment`. All of them run from
  the project's `base_path`, so `gh` infers the repo from its git remote --
  `iter` never stores an "owner/repo" string itself. Filing issues under a
  `github_project` additionally needs a token with Projects access.

## Shell completion

```sh
source <(COMPLETE=zsh iter)
```

gets you tab-completion on project names (`project edit/delete/info`,
`task new`, `task pull`/`task push`) and tasks (everywhere a task is
expected): `<project>/<title>`, or the id for a repeated title.

## Building

```sh
cargo build --release
cargo install --path crates/iter-cli
```

The code is a Cargo workspace: `iter-core` (the library every front end sits
on), `iter-cli` (the `iter` binary), `iter-web` (`iter serve`), `iter-mcp` (`iter mcp`), `iter-voice`
(`iter listen`, behind the `voice` feature, on by default) and `iter-macros`. `cargo build` builds the binary. The `iter serve` web UI is the
default `web` feature of `iter-cli` and needs Rust 1.98+; the default `voice`
feature compiles whisper.cpp on the first build (cmake needed, a minute or
more), and `--no-default-features --features web,mcp` leaves it out;
`cargo build --release --no-default-features` builds the CLI alone. The tests
are `cargo test --workspace` and `cargo test -p iter-cli --no-default-features`.

To have every commit check that both test builds still compile, enable the
pre-commit hook in `.githooks/` once per clone:

```sh
git config core.hooksPath .githooks
```

It runs `cargo test --workspace --no-run` and
`cargo test -p iter-cli --no-default-features --no-run`, and blocks the commit if either fails (skip once with
`git commit --no-verify`).
