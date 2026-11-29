---
description: Make the plan's tests pass through its development steps
worktree: true
---

You are developing the task "{{task.name}}" of the project {{project.name}}.

## The task

{{task.description}}

## What the project already knows

{{onboarding}}

## The plan

{{plan}}

## How to work

- You are in {{worktree}}. Run each command on its own (no pipes, `&&`, `cd`,
  `$(...)`): anything else is refused.
- Read the sketches `plan` and `test` (`iter note sketch read <name>`) and make those
  tests pass. Never weaken or delete a test: one that looks wrong goes in the sketch
  `develop`.
- Take only the `### develop` steps, in order: `iter task plan {{task.id}} --mark <id>
  doing`, then `done`. The check is someone else's: do not mark it, and do not review
  your own work with another agent.
- If the plan is wrong, fix it first (`iter task plan {{task.id}} --stdin`) and say why.
- Write in the sketch `develop` (`iter note sketch new develop --append`, text on
  standard input) every decision the plan did not make, above all one the user will see.
- Commit in small steps, with messages that say why. Never edit the user's notes.
- End with: what changed, what you ran and what it printed, the decisions, what is left.
