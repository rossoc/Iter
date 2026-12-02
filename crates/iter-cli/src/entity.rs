//! The `new`/`edit`/`delete` bodies every named entity shares. A command
//! only says what is particular to it -- the template to start from, a
//! check beyond [`Named::validate`] -- and the editor round trip, the write
//! and the message come from here.

use crate::editor::{edit_in_editor, edited, print_buffer, unchanged};
use iter_core::db::{Db, Table};
use iter_core::error::Result;
use iter_core::models::{Editable, GroupEdit, Named, Project, ProjectGroup};

pub(crate) fn create<T: Named + Editable>(db: &Db, template: &T) -> Result<()> {
    edited(template, T::KIND, "created", |mut item| {
        item.validate()?;
        db.insert(&item)?;
        Ok(format!("created {} '{}'", T::KIND, item.name()))
    })
}

/// `iter <entity> edit`: `fixup` restores what the buffer doesn't carry (or refuses changes).
/// `pending` says `existing` already differs from the stored row in a way the buffer can't show
/// (a flag like `project edit --board`), so quitting without changes still saves it.
pub(crate) fn update<T: Named + Editable + Clone>(
    db: &Db,
    existing: &T,
    pending: bool,
    fixup: impl FnOnce(&mut T) -> Result<()>,
) -> Result<()> {
    let mut item = match edit_in_editor(existing)? {
        Some(item) => item,
        None if pending => existing.clone(),
        None => return unchanged(T::KIND, "updated"),
    };
    fixup(&mut item)?;
    item.validate()?;
    db.update(existing.id(), &item)?;
    println!("updated {} '{}'", T::KIND, item.name());
    Ok(())
}

/// What a group's edit opens: the group and the names of its projects.
fn group_edit<G: ProjectGroup + Table>(db: &Db, existing: G) -> Result<GroupEdit<G>> {
    let projects = db
        .projects_in::<G>(existing.id())?
        .into_iter()
        .map(|p| p.name)
        .collect();
    Ok(GroupEdit {
        group: existing,
        projects,
    })
}

/// `iter <group> edit --print`: the buffer [`update_group`] would open.
pub(crate) fn print_group<G: ProjectGroup + Table + Editable>(db: &Db, existing: G) -> Result<()> {
    print_buffer(&group_edit(db, existing)?)
}

/// Edits a group and its roster together; saving makes the listed projects the membership.
pub(crate) fn update_group<G: ProjectGroup + Table + Editable>(db: &Db, existing: G) -> Result<()> {
    let id = existing.id();
    let template = group_edit(db, existing)?;
    edited(&template, G::KIND, "updated", |edit| {
        let mut group = edit.group;
        group.validate()?;
        // Resolved before anything is written, so an unknown name leaves
        // the group untouched.
        let project_ids = db.ids_by_name::<Project>(&edit.projects)?;
        db.save_group(id, &group, &project_ids)?;
        Ok(format!("updated {} '{}'", G::KIND, group.name()))
    })
}

/// Deletes a board/organization row only; `ON DELETE SET NULL` detaches its projects, and the
/// message says how many.
pub(crate) fn delete_group<G: ProjectGroup>(db: &Db, group: &G) -> Result<()> {
    let id = group.id();
    let kept = db.projects_in::<G>(id)?.len();
    db.delete::<G>(id)?;
    println!("{}", deleted_message::<G>(group.name(), kept));
    Ok(())
}

fn deleted_message<G: ProjectGroup>(name: &str, kept: usize) -> String {
    let suffix = match kept {
        0 => String::new(),
        1 => format!(" -- 1 project kept, now {}", G::DETACHED),
        n => format!(" -- {n} projects kept, now {}", G::DETACHED),
    };
    format!("deleted {} '{name}'{suffix}", G::KIND)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::models::{Board, Organization};

    #[test]
    fn a_deleted_group_says_how_many_projects_it_left_behind() {
        assert_eq!(deleted_message::<Board>("work", 0), "deleted board 'work'");
        assert_eq!(
            deleted_message::<Board>("work", 1),
            "deleted board 'work' -- 1 project kept, now on no board"
        );
        assert_eq!(
            deleted_message::<Organization>("acme", 3),
            "deleted organization 'acme' -- 3 projects kept, now without an organization"
        );
    }
}
