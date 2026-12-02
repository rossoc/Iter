---
description: Carry on with a task after the machine restarted and its session came back
---

The machine restarted while you were working on "{{task.name}}" in the project
{{project.name}}. Your session was started again with `claude --continue`, so this
conversation is back, and the worktree kept everything, committed or not.

Carry on from where you stopped:

1. Run `git status` and `git log --oneline -5` to see what you had done.
2. Read the sketches (`iter note sketch list`, then `iter note sketch read <name>`) and the
   plan (`iter task plan {{task.id}} --show`): a step marked doing is the one you were on.
3. Finish that step and go on as you were asked before the restart.
