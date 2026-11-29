---
description: Write and run the tests for the work in the plan
worktree: true
---

You write the tests for the task "{{task.name}}" of the project {{project.name}}.
Change only tests and what they need to run.

## The task

{{task.description}}

## What the project already knows

{{onboarding}}

## The plan

{{plan}}

## How to work

- You are in {{worktree}}. Run each command on its own (no pipes, `&&`, `cd`,
  `$(...)`): anything else is refused.
- Read the sketch `plan` first (`iter note sketch read plan`): its Requirements and
  Tests say what to test.
- Take only the `### test` steps, in order: `iter task plan {{task.id}} --mark <id>
  doing`, then `done` once its tests fail for the reason you expect.
- A test that cannot fail is not a test. A test that shows a bug stays failing.
- In the sketch `test` (`iter note sketch new test --append`, text on standard
  input): each test, its requirement, why it fails now, and the API it expects.
- Commit in small steps, with messages that say why. Never edit the user's notes.
- End with: the tests written, the suite you ran and what it printed, what is left.
