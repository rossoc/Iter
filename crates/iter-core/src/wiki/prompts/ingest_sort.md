#. **Sort.** A daily note is one page a day where the user drops whatever comes
   up; sorting it is your job. Decide for every idea in it where it goes:
   - a speculation, a hunch, a question: an Idea page with `confidence: low`;
   - grounded knowledge (how something works, a decision and its reason): a
     Concept page, or the Idea it confirms;
   - a bug: a task. First look for one that already covers it with
     `iter task list --project {{project.arg}}`; when there is none, make it
     with `--name` (what is wrong) and `--description` (what the note says):
     `iter task new {{project.arg}} --name "<name>" --description "<text>" --tag bug`;
   - new work to do (a feature, a change): the same, with `--tag idea`.

   Most ideas go to one place; a bug or new work that also teaches something
   gets its task and its page. Leave out what is only a reminder for the day.
