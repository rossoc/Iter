//! Task, card, priority and tag queries.

use super::*;

/// What SQL decides of a task list's search (`?q=`): its status and tag terms, as
/// `front::query::TaskQuery` hands them down; the other terms are matched by the caller.
#[derive(Debug, Default)]
pub struct ListFilter<'a> {
    /// Each (negated, statuses): the task's status is (not) one of them.
    pub statuses: Vec<(bool, &'a [TaskStatus])>,
    /// Each (negated, name lowercased): the task carries (not) a tag whose name lowercases to it.
    pub tags: Vec<(bool, &'a str)>,
}

impl ListFilter<'_> {
    /// Whether the filter keeps every task (no status nor tag term).
    pub fn is_empty(&self) -> bool {
        self.statuses.is_empty() && self.tags.is_empty()
    }
}

impl Db {
    /// Task `id` with its project, or `None` when there is no such task.
    pub fn task_with_project(&self, id: i64) -> Result<Option<(Project, Task)>> {
        let Some(task) = self.get::<Task>(id)? else {
            return Ok(None);
        };
        let project = self.require(task.project_id, "project", "task")?;
        Ok(Some((project, task)))
    }

    /// Points `task` (row `id`, in project `from`) at project `to`; nothing is written. The move
    /// lands when [`Self::save_task`] writes the row, in the same transaction as its tags, so a
    /// failed save leaves the task in `from`. A task with a session cannot move: its worktree
    /// and branch live in `from`'s repo.
    pub fn move_task(&self, id: i64, task: &mut Task, from: &Project, to: &Project) -> Result<()> {
        if to.id() != from.id() {
            if self.find_session_config_by_task(id)?.is_some() {
                return Err(IterError::TaskHasSession(task.label(from).to_string()));
            }
            task.project_id = to.id();
        }
        Ok(())
    }

    /// Every task on board `id`'s projects as a [`Card`], by project then task; three queries.
    pub fn cards(&self, board_id: i64) -> Result<Vec<Card>> {
        let mut tasks = self.tasks_of::<Board>(board_id, false)?;
        Self::sort_by_project(&mut tasks);
        self.with_priorities(board_id, tasks, false)
    }

    /// [`Self::cards`] of unfinished tasks only (filtered in SQL), unordered.
    pub fn cards_unfinished(&self, board_id: i64) -> Result<Vec<Card>> {
        let tasks = self.tasks_of::<Board>(board_id, true)?;
        self.with_priorities(board_id, tasks, true)
    }

    /// The unfinished cards of board `id` placed on the matrix (what its quadrants show when the
    /// backlog is folded to a count, [`Self::count_unplaced`]), unordered.
    pub fn cards_placed(&self, board_id: i64) -> Result<Vec<Card>> {
        let tasks = self.tasks_of_where::<Board>(
            board_id,
            &format!("{} AND t.matrix_placed = 1", and_unfinished("t.", true)),
            [],
        )?;
        self.with_their_priorities(tasks)
    }

    /// The unfinished cards of board `id` scheduled on `day` (what the agenda's hours show when its
    /// side is folded to counts, [`Self::count_unscheduled`]), unordered.
    pub fn cards_on_day(&self, board_id: i64, day: NaiveDate) -> Result<Vec<Card>> {
        let (lower, upper) = range_bounds(Some(day), day);
        let tasks = self.tasks_of_where::<Board>(
            board_id,
            &format!(
                "{} AND t.start_time >= ?2 AND t.start_time < ?3",
                and_unfinished("t.", true)
            ),
            [Value::Text(lower), Value::Text(upper)],
        )?;
        self.with_their_priorities(tasks)
    }

    /// How many unfinished cards of board `id` wait off the matrix (its Backlog), unread.
    pub fn count_unplaced(&self, board_id: i64) -> Result<usize> {
        self.count_tasks(
            &format!(
                "project_id IN (SELECT id FROM projects WHERE board_id = ?1){} AND matrix_placed = 0",
                and_unfinished("", true)
            ),
            board_id,
        )
    }

    /// What the agenda's side lists hold for `day` seen on `today`, unread: the unscheduled cards
    /// (overdue ones included) and the overdue ones (scheduled before `today`, not on `day`), as
    /// [`crate::front::day::split`] counts them.
    pub fn count_unscheduled(
        &self,
        board_id: i64,
        day: NaiveDate,
        today: NaiveDate,
    ) -> Result<(usize, usize)> {
        let (day_start, day_end) = range_bounds(Some(day), day);
        let (today_start, _) = range_bounds(Some(today), today);
        let (unscheduled, overdue): (i64, i64) = self
            .conn
            .prepare_cached(&format!(
                "SELECT COALESCE(SUM(overdue OR start_time IS NULL), 0), COALESCE(SUM(overdue), 0)
                 FROM (SELECT start_time, (start_time IS NOT NULL AND start_time < ?4
                         AND NOT (start_time >= ?2 AND start_time < ?3)) AS overdue
                       FROM tasks
                       WHERE project_id IN (SELECT id FROM projects WHERE board_id = ?1){})",
                and_unfinished("", true)
            ))?
            .query_row(params![board_id, day_start, day_end, today_start], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        Ok((unscheduled as usize, overdue as usize))
    }

    /// `tasks` as cards, with the flags of every task (unfinished ones when `unfinished`) of
    /// board `board_id`: one query, for a page that shows most of the board.
    pub(super) fn with_priorities(
        &self,
        board_id: i64,
        tasks: Vec<(String, Task)>,
        unfinished: bool,
    ) -> Result<Vec<Card>> {
        let priorities = self.priorities_of::<Board>(board_id, unfinished)?;
        Ok(Self::as_cards(tasks, &priorities))
    }

    /// `tasks` as cards, with the flags of these tasks only: for a page that shows a few cards
    /// of a board (a folded side), whose other tasks' flags would be read for nothing.
    fn with_their_priorities(&self, tasks: Vec<(String, Task)>) -> Result<Vec<Card>> {
        let ids: Vec<i64> = tasks.iter().filter_map(|(_, task)| task.id).collect();
        let rows = self.query_all(
            // CROSS JOIN keeps `task_tags` outer: looked up by the ids (its key leads with
            // `task_id`), not by every flagged task of the database
            "SELECT tt.task_id, g.name FROM task_tags tt
             CROSS JOIN tags g ON g.id = tt.tag_id
             WHERE g.name IN (?1, ?2) AND tt.task_id IN (SELECT value FROM json_each(?3))",
            params![URGENT_TAG, IMPORTANT_TAG, json_ids(&ids)],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
        )?;
        Ok(Self::as_cards(tasks, &Self::priorities_from(rows)))
    }

    fn as_cards(tasks: Vec<(String, Task)>, priorities: &HashMap<i64, Priority>) -> Vec<Card> {
        tasks
            .into_iter()
            .map(|(project, task)| Card {
                label: TaskLabel {
                    id: task.id(),
                    project,
                    title: task.name.clone(),
                }
                .to_string(),
                priority: priorities.get(&task.id()).copied().unwrap_or_default(),
                task,
            })
            .collect()
    }

    /// (task id, flag tag name) rows as each task's [`Priority`].
    fn priorities_from(rows: Vec<(i64, String)>) -> HashMap<i64, Priority> {
        let mut out: HashMap<i64, Priority> = HashMap::new();
        for (task_id, tag) in rows {
            let priority = out.entry(task_id).or_default();
            match tag == URGENT_TAG {
                true => priority.urgent = true,
                false => priority.important = true,
            }
        }
        out
    }

    /// Urgent and Important tag colors, in that order; both are seeded, so a missing one is an error.
    pub fn priority_colors(&self) -> Result<(String, String)> {
        let rows: HashMap<String, String> = self
            .query_all(
                "SELECT name, color FROM tags WHERE name IN (?1, ?2)",
                params![URGENT_TAG, IMPORTANT_TAG],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )?
            .into_iter()
            .collect();
        let color = |name: &str| {
            rows.get(name).cloned().ok_or_else(|| IterError::NotFound {
                kind: Tag::KIND,
                name: name.to_string(),
            })
        };
        Ok((color(URGENT_TAG)?, color(IMPORTANT_TAG)?))
    }

    /// The [`Priority`] of every task in group `id`, by task id; absent means neither flag.
    /// Finished tasks are left out when `unfinished`.
    pub(super) fn priorities_of<G: ProjectGroup>(
        &self,
        id: i64,
        unfinished: bool,
    ) -> Result<HashMap<i64, Priority>> {
        let rows = self.query_all(
            &format!(
                "SELECT tt.task_id, g.name FROM task_tags tt
                 JOIN tags g ON g.id = tt.tag_id
                 JOIN tasks t ON t.id = tt.task_id
                 JOIN projects p ON p.id = t.project_id
                 WHERE g.name IN (?1, ?2) AND p.{} = ?3{}",
                G::MEMBER_COLUMN,
                and_unfinished("t.", unfinished)
            ),
            params![URGENT_TAG, IMPORTANT_TAG, id],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
        )?;
        Ok(Self::priorities_from(rows))
    }

    /// Stores `task` as row `id` and, when `priority` is some, sets its flags in the same
    /// transaction, so a board drop changes both or neither.
    pub fn update_placed(&self, id: i64, task: &Task, priority: Option<Priority>) -> Result<()> {
        self.atomically(|| {
            self.update(id, task)?;
            match priority {
                Some(priority) => self.set_priority(id, priority),
                None => Ok(()),
            }
        })
    }

    pub fn set_priority(&self, task_id: i64, priority: Priority) -> Result<()> {
        for (tag, on) in [
            (URGENT_TAG, priority.urgent),
            (IMPORTANT_TAG, priority.important),
        ] {
            let sql = match on {
                true => {
                    "INSERT OR IGNORE INTO task_tags (task_id, tag_id)
                     SELECT ?1, id FROM tags WHERE name = ?2"
                }
                false => {
                    "DELETE FROM task_tags
                     WHERE task_id = ?1 AND tag_id = (SELECT id FROM tags WHERE name = ?2)"
                }
            };
            self.conn
                .prepare_cached(sql)?
                .execute(params![task_id, tag])?;
        }
        Ok(())
    }

    pub fn tags_for_task(&self, task_id: i64) -> Result<Vec<Tag>> {
        self.find_all(
            "WHERE id IN (SELECT tag_id FROM task_tags WHERE task_id = ?1) ORDER BY name",
            params![task_id],
        )
    }

    /// Replaces the tags on `task_id` with exactly `tag_ids`.
    pub fn set_task_tags(&self, task_id: i64, tag_ids: &[i64]) -> Result<()> {
        self.atomically(|| self.replace_task_tags(task_id, tag_ids))
    }

    /// [`Self::set_task_tags`] for a caller with a transaction open ([`Db::atomically`]).
    pub fn replace_task_tags(&self, task_id: i64, tag_ids: &[i64]) -> Result<()> {
        self.conn
            .execute("DELETE FROM task_tags WHERE task_id = ?1", params![task_id])?;
        let mut insert = self
            .conn
            .prepare_cached("INSERT OR IGNORE INTO task_tags (task_id, tag_id) VALUES (?1, ?2)")?;
        for tag_id in tag_ids {
            insert.execute(params![task_id, tag_id])?;
        }
        Ok(())
    }

    /// Writes `task` with exactly `tag_ids` in one transaction (insert when `id` is `None`);
    /// returns its id.
    pub fn save_task(&self, id: Option<i64>, task: &Task, tag_ids: &[i64]) -> Result<i64> {
        self.atomically(|| self.write_task(id, task, tag_ids))
    }

    /// [`Self::save_task`] for a caller with a transaction open ([`Db::atomically`]), which makes
    /// its tags in the same one.
    pub fn write_task(&self, id: Option<i64>, task: &Task, tag_ids: &[i64]) -> Result<i64> {
        let saved = match id {
            Some(id) => {
                self.update(id, task)?;
                id
            }
            None => self.insert(task)?,
        };
        if id.is_some() || !tag_ids.is_empty() {
            self.replace_task_tags(saved, tag_ids)?;
        }
        Ok(saved)
    }

    /// The tasks of a project titled `title` (titles may repeat), by id.
    pub fn tasks_titled(&self, project_id: i64, title: &str) -> Result<Vec<Task>> {
        self.find_all(
            "WHERE project_id = ?1 AND name = ?2 ORDER BY id",
            params![project_id, title],
        )
    }

    /// Task count of a project, unread (tab badge).
    pub fn count_tasks_for_project(&self, project_id: i64) -> Result<usize> {
        self.count_tasks("project_id = ?1", project_id)
    }

    pub fn tasks_for_project(&self, project_id: i64) -> Result<Vec<Task>> {
        self.find_all("WHERE project_id = ?1 ORDER BY name", params![project_id])
    }

    /// Every task of any of `project_ids`, by project then name; one query.
    pub fn tasks_for_projects(&self, project_ids: &[i64]) -> Result<Vec<Task>> {
        self.find_all(
            "WHERE project_id IN (SELECT value FROM json_each(?1)) ORDER BY project_id, name",
            params![json_ids(project_ids)],
        )
    }

    /// Tag names per task id, one query; untagged tasks are absent.
    pub fn tag_names_for_tasks(&self, ids: &[i64]) -> Result<HashMap<i64, Vec<String>>> {
        let rows = self.query_all(
            "SELECT tt.task_id, g.name FROM task_tags tt
             JOIN tags g ON g.id = tt.tag_id
             WHERE tt.task_id IN (SELECT value FROM json_each(?1))
             ORDER BY g.name",
            params![json_ids(ids)],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
        )?;
        let mut names: HashMap<i64, Vec<String>> = HashMap::new();
        for (task, name) in rows {
            names.entry(task).or_default().push(name);
        }
        Ok(names)
    }

    /// The tasks of group `id` (an organization) that `filter` lets by, each with its project's
    /// name, unordered. See [`Self::listed_tasks`].
    pub fn listed_tasks_in<G: ProjectGroup>(
        &self,
        id: i64,
        filter: &ListFilter,
    ) -> Result<Vec<(String, Task)>> {
        self.listed_tasks(&format!("p.{} = ?", G::MEMBER_COLUMN), id, filter)
    }

    /// The tasks of project `project_id` that `filter` lets by, each with its project's name,
    /// unordered. See [`Self::listed_tasks`].
    pub fn listed_project_tasks(
        &self,
        project_id: i64,
        filter: &ListFilter,
    ) -> Result<Vec<(String, Task)>> {
        self.listed_tasks("t.project_id = ?", project_id, filter)
    }

    /// The tasks in `scope` (a condition over `t` and `p`, one `?` bound to `id`) that `filter`
    /// lets by, with their project's name, unordered (the caller sorts what it keeps). Status
    /// terms are `t.status [NOT] IN`; a tag term names the tags whose name lowercases to it,
    /// resolved here over the small tags table, then `[NOT] EXISTS`: one naming no tag keeps
    /// nothing, negated everything. No tag row of a task is read, and a listed task comes without
    /// its long text (`description`, `branch_prefix`).
    fn listed_tasks(
        &self,
        scope: &str,
        id: i64,
        filter: &ListFilter,
    ) -> Result<Vec<(String, Task)>> {
        let not = |negated: bool| if negated { "NOT " } else { "" };
        let mut sql = format!(
            "SELECT {}, p.name FROM tasks t JOIN projects p ON p.id = t.project_id WHERE {scope}",
            task_columns("t.", true)
        );
        // anonymous `?`s, bound in the order they are written
        let mut values = vec![Value::Integer(id)];
        for (negated, statuses) in &filter.statuses {
            let marks = vec!["?"; statuses.len()].join(", ");
            sql.push_str(&format!(" AND t.status {}IN ({marks})", not(*negated)));
            values.extend(statuses.iter().map(|s| Value::Text(s.as_str().to_string())));
        }
        let tags: Vec<(i64, String)> = match filter.tags.is_empty() {
            false => self.query_all("SELECT id, name FROM tags", [], |row| {
                Ok((row.get(0)?, row.get::<_, String>(1)?.to_lowercase()))
            })?,
            true => Vec::new(),
        };
        for (negated, wanted) in &filter.tags {
            let ids: Vec<i64> = tags
                .iter()
                .filter(|(_, name)| name == wanted)
                .map(|(id, _)| *id)
                .collect();
            sql.push_str(&format!(
                " AND {}EXISTS (SELECT 1 FROM task_tags tt WHERE tt.task_id = t.id
                   AND tt.tag_id IN (SELECT value FROM json_each(?)))",
                not(*negated)
            ));
            values.push(Value::Text(json_ids(&ids)));
        }
        let name = Task::COLUMNS.len() + 1;
        self.query_all(&sql, params_from_iter(values), |row| {
            Ok((row.get::<_, String>(name)?, Task::from_row(row)?))
        })
    }

    /// The tasks of any of `project_ids` with a session *starting* in the range, each once, by
    /// project id then name: what a report shows, read without the tasks it leaves out. One query.
    pub fn tasks_with_sessions_in_range(
        &self,
        project_ids: &[i64],
        from: Option<NaiveDate>,
        to: NaiveDate,
    ) -> Result<Vec<Task>> {
        let (lower, upper) = range_bounds(from, to);
        self.find_all(
            "WHERE project_id IN (SELECT value FROM json_each(?1))
               AND id IN (SELECT task_id FROM sessions WHERE start >= ?2 AND start < ?3)
             ORDER BY project_id, name",
            params![json_ids(project_ids), lower, upper],
        )
    }

    /// Every task as a [`TaskLabel`], by project, title and id, optionally narrowed by project
    /// and statuses (empty = all): what `iter task list` prints.
    pub fn task_labels(
        &self,
        project: Option<&str>,
        statuses: &[TaskStatus],
    ) -> Result<Vec<TaskLabel>> {
        let counted = self.task_labels_counted(project, statuses)?;
        Ok(counted.into_iter().map(|(label, _)| label).collect())
    }

    /// [`task_labels`](Self::task_labels), each with how many tasks of its project share its title
    /// (counted over all statuses): one query, since completion runs it on every TAB.
    pub fn task_labels_counted(
        &self,
        project: Option<&str>,
        statuses: &[TaskStatus],
    ) -> Result<Vec<(TaskLabel, usize)>> {
        let mut sql = String::from(
            "SELECT p.name, t.name, t.id, (SELECT COUNT(*) FROM tasks s \
             WHERE s.project_id = t.project_id AND s.name = t.name) \
             FROM tasks t JOIN projects p ON p.id = t.project_id",
        );
        let mut clauses = Vec::new();
        if project.is_some() {
            clauses.push("p.name = ?".to_string());
        }
        if !statuses.is_empty() {
            let placeholders = vec!["?"; statuses.len()].join(", ");
            clauses.push(format!("t.status IN ({placeholders})"));
        }
        if !clauses.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&clauses.join(" AND "));
        }
        sql.push_str(" ORDER BY p.name, t.name, t.id");

        // Anonymous `?` so the filters compose.
        let mut values: Vec<Value> = Vec::new();
        values.extend(project.map(|name| Value::Text(name.to_string())));
        values.extend(statuses.iter().map(|s| Value::Text(s.as_str().to_string())));

        self.query_all(&sql, params_from_iter(values), |row| {
            let label = TaskLabel {
                project: row.get(0)?,
                title: row.get(1)?,
                id: row.get(2)?,
            };
            Ok((label, row.get::<_, i64>(3)? as usize))
        })
    }
}
