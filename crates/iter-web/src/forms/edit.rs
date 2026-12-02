//! The shape every edit page shares: `GET` loads a row and what its form shows; `POST` applies the form, saves (or creates) and redirects, or shows the form again with the error.

use crate::prelude::*;
use iter_core::db::{Db, Table};

/// The field names every edit form shares.
pub(crate) const NAME: &str = "name";
pub(crate) const DESCRIPTION: &str = "description";

pub(crate) trait EditForm {
    type Row: Table + Clone;

    fn saved(id: i64) -> String;

    fn apply(&self, row: Self::Row) -> (Self::Row, iter_core::error::Result<()>);

    /// The field an error is about (marked invalid, pointing at the error notice); defaults to the name field.
    fn field(error: &iter_core::error::IterError) -> Option<&'static str> {
        name_field(error)
    }

    fn refusal(error: &iter_core::error::IterError) -> FormError {
        FormError::new(error, Self::field(error))
    }

    fn save(&self, db: &Db, id: i64, row: &Self::Row) -> iter_core::error::Result<()> {
        db.update(id, row)
    }

    fn insert(&self, db: &Db, row: &Self::Row) -> iter_core::error::Result<i64> {
        db.insert(row)
    }
}

pub(crate) fn name_field(error: &iter_core::error::IterError) -> Option<&'static str> {
    use iter_core::error::IterError::{CommaInName, EmptyName, NameTaken, SlashInName};
    match error {
        EmptyName(_) | NameTaken { .. } | CommaInName { .. } | SlashInName { .. } => Some(NAME),
        _ => None,
    }
}

pub(crate) struct Loaded<R, X> {
    pub row: R,
    pub extra: X,
}

/// `row` holds what was typed (maybe empty); `stored` is the row as stored, for the breadcrumb and title.
pub(crate) struct Refused<R, X> {
    pub row: R,
    pub stored: R,
    pub extra: X,
    pub error: FormError,
}

pub(crate) fn load<R: Table, X>(
    id: i64,
    extra: impl FnOnce(&Db, &R) -> topcoat::Result<X>,
) -> topcoat::Result<Loaded<R, X>> {
    let db = fresh_db()?;
    let row = db.get::<R>(id)?.ok_or_not_found()?;
    Ok(Loaded {
        extra: extra(&db, &row)?,
        row,
    })
}

/// [`load`] for a form whose choices include its own table's rows: read once, row `id` taken out (a 404 when missing).
pub(crate) fn load_among<R: Table, X>(
    id: i64,
    extra: impl FnOnce(&Db, &[R]) -> topcoat::Result<X>,
) -> topcoat::Result<Loaded<R, X>> {
    let db = fresh_db()?;
    let mut rows = db.list::<R>()?;
    let at = rows.iter().position(|r| r.id() == id).ok_or_not_found()?;
    let row = rows.swap_remove(at);
    Ok(Loaded {
        extra: extra(&db, &rows)?,
        row,
    })
}

/// A submission that doesn't validate or save comes back as the page to show again.
pub(crate) fn submit<F: EditForm, X>(
    id: i64,
    form: &F,
    extra: impl FnOnce(&Db, &F::Row) -> topcoat::Result<X>,
) -> topcoat::Result<Refused<F::Row, X>> {
    let db = fresh_db()?;
    let existing = db.get::<F::Row>(id)?.ok_or_not_found()?;
    settle(
        &db,
        form,
        existing,
        extra,
        |db, row| {
            form.save(db, id, row)?;
            Ok(id)
        },
        F::saved,
    )
}

/// The create twin of [`submit`].
pub(crate) fn create_to<F: EditForm, S, X>(
    form: &F,
    start: impl FnOnce(&Db) -> topcoat::Result<(F::Row, S)>,
    extra: impl FnOnce(&Db, S) -> topcoat::Result<X>,
    land: impl FnOnce(i64) -> String,
) -> topcoat::Result<Refused<F::Row, X>> {
    let db = fresh_db()?;
    let (template, seed) = start(&db)?;
    settle(
        &db,
        form,
        template,
        |db, _| extra(db, seed),
        |db, row| form.insert(db, row),
        land,
    )
}

fn settle<F: EditForm, X>(
    db: &Db,
    form: &F,
    stored: F::Row,
    extra: impl FnOnce(&Db, &F::Row) -> topcoat::Result<X>,
    write: impl FnOnce(&Db, &F::Row) -> iter_core::error::Result<i64>,
    land: impl FnOnce(i64) -> String,
) -> topcoat::Result<Refused<F::Row, X>> {
    let (row, valid) = form.apply(stored.clone());
    match valid.and_then(|()| write(db, &row)) {
        Ok(id) => Err(see_other(land(id)).into()),
        Err(error) => Ok(Refused {
            extra: extra(db, &stored)?,
            row,
            stored,
            error: F::refusal(&error),
        }),
    }
}

/// Task 181 R5: the shared flow with a stand-in form over boards (a name and nothing else). Each
/// test reads the config's database, so it runs again in a child with a scratch config folder.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::isolated_in;
    use iter_core::models::{Board, require_name};
    use std::cell::Cell;
    use topcoat::router::error::SeeOther;

    /// Types `name` into a board's form.
    struct Rename(&'static str);

    impl EditForm for Rename {
        type Row = Board;

        fn saved(id: i64) -> String {
            format!("/saved/{id}")
        }

        fn apply(&self, mut row: Board) -> (Board, iter_core::error::Result<()>) {
            row.name = self.0.to_string();
            let valid = require_name("board", &row.name);
            (row, valid)
        }
    }

    /// Where a successful flow redirects (303), or a panic naming what came back instead.
    fn landed<X>(answer: topcoat::Result<Refused<Board, X>>) -> String {
        let error = match answer {
            Ok(refused) => panic!("refused: {}", refused.error.message),
            Err(error) => error,
        };
        let see = error
            .downcast_cloned::<SeeOther>()
            .unwrap_or_else(|_| panic!("a 303, not another error"));
        format!("{see:?}")
    }

    fn refused<X>(answer: topcoat::Result<Refused<Board, X>>) -> Refused<Board, X> {
        match answer {
            Ok(refused) => refused,
            Err(_) => panic!("saved, not refused"),
        }
    }

    fn board(db: &Db, name: &str) -> i64 {
        db.insert(&iter_core::fixtures::board(name))
            .expect("board inserts")
    }

    /// A valid edit saves and goes to `saved(id)` without running `extra`; an invalid one (empty,
    /// or a name another board has) keeps what was typed in `row`, the stored row in `stored`,
    /// says the error on the name field, saves nothing, and runs `extra` once.
    #[test]
    fn submit_saves_and_redirects_or_refuses_with_the_typed_values() {
        if isolated_in(
            module_path!(),
            "submit_saves_and_redirects_or_refuses_with_the_typed_values",
            None,
        ) {
            return;
        }
        let db = fresh_db().expect("the scratch database");
        let id = board(&db, "Week");
        board(&db, "Taken");
        let ran = Cell::new(0);
        let extra = |_: &Db, _: &Board| {
            ran.set(ran.get() + 1);
            Ok(())
        };

        let to = landed(submit(id, &Rename("Month"), extra));
        assert!(to.contains(&format!("\"/saved/{id}\"")), "{to}");
        assert_eq!(ran.get(), 0, "extra runs only on a refusal");
        let stored: Board = db.get(id).expect("reads").expect("there");
        assert_eq!(stored.name, "Month", "saved");

        for typed in ["  ", "Taken"] {
            let before = ran.get();
            let back = refused(submit(id, &Rename(typed), extra));
            assert_eq!(back.row.name, typed, "the typed value is kept");
            assert_eq!(
                back.stored.name, "Month",
                "the stored row is the stored one"
            );
            assert_eq!(
                back.error.field,
                Some(NAME),
                "{typed:?}: {}",
                back.error.message
            );
            assert!(!back.error.message.is_empty());
            assert_eq!(
                ran.get(),
                before + 1,
                "{typed:?}: extra runs on the refusal"
            );
            let stored: Board = db.get(id).expect("reads").expect("there");
            assert_eq!(stored.name, "Month", "{typed:?}: nothing saved");
        }
    }

    /// The create twin: a valid form inserts and lands on `land(new id)` without `extra`; an
    /// invalid one inserts nothing, keeps the typed row and hands `extra` the seed.
    #[test]
    fn create_to_inserts_and_lands_or_refuses() {
        if isolated_in(
            module_path!(),
            "create_to_inserts_and_lands_or_refuses",
            None,
        ) {
            return;
        }
        let db = fresh_db().expect("the scratch database");
        let ran = Cell::new(None);
        let create = |name: &'static str| {
            create_to(
                &Rename(name),
                |_| Ok((Board::template(), 7)),
                |_, seed: i32| {
                    ran.set(Some(seed));
                    Ok(())
                },
                |id| format!("/made/{id}"),
            )
        };

        let to = landed(create("Fresh"));
        assert_eq!(ran.get(), None, "extra runs only on a refusal");
        let made: Vec<Board> = db.list().expect("boards");
        let fresh = made.iter().find(|b| b.name == "Fresh").expect("inserted");
        assert!(to.contains(&format!("\"/made/{}\"", fresh.id())), "{to}");

        let back = refused(create(""));
        assert_eq!(back.row.name, "");
        assert_eq!(back.error.field, Some(NAME));
        assert_eq!(ran.get(), Some(7), "extra gets the seed");
        assert_eq!(
            db.list::<Board>().expect("boards").len(),
            made.len(),
            "nothing inserted"
        );
    }
}
