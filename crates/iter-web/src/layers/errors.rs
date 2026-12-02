//! What a handler's failure answers: a refusal the user can act on is a 400, a fault of the
//! machine a 500. The 400 and 404 pages themselves are `pages/site/error_page.rs`.

/// A refusal the user can act on is a 400 with the message; a fault of the machine is a 500 with the detail on the terminal, not echoed into a page.
pub fn refused(error: iter_core::error::IterError) -> topcoat::Error {
    use iter_core::error::IterError::{Db, Io, Spawn};
    use topcoat::router::error::{bad_request, internal_server_error};
    match error {
        Db(_) | Io(_) | Spawn { .. } => {
            eprintln!("iter: {error}");
            internal_server_error(error).into()
        }
        user => bad_request(user.to_string()).into(),
    }
}
