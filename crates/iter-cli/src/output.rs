//! How commands print. The `list` commands emit YAML so their output pipes
//! into anything; the `info` reports render themselves (see
//! [`iter_core::reporting::Report`]); the commands an agent calls answer in the
//! [`Format`] it asks for.

use iter_core::db::{Db, Table};
use iter_core::error::{IterError, Result};
use iter_core::models::Named;
use iter_core::models::Session;
use iter_core::reporting::{DateRange, Header, total_minutes};
use serde::Serialize;

/// Prints `value` as YAML: what every `list` emits.
pub(crate) fn print_yaml<T: serde::Serialize>(value: &T) -> Result<()> {
    print!("{}", serde_yaml::to_string(value)?);
    Ok(())
}

/// `iter <entity> list`: every `T`'s name as a YAML list.
pub(crate) fn list_names<T: Table + Named>(db: &Db) -> Result<()> {
    print_yaml(&db.names::<T>()?)
}

/// The header of an `info` report on `item` over `range`: its time is the union of `sessions`,
/// so hours spent on two things at once are not counted twice.
pub(crate) fn report_header<T: Serialize>(
    (name, description): (String, &str),
    item: &T,
    range: DateRange,
    sessions: &[Session],
    now: chrono::NaiveDateTime,
) -> Result<Header> {
    Header::of(name, description, item, range, total_minutes(sessions, now))
}

#[derive(clap::ValueEnum, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    /// Readable lines
    #[default]
    Text,
    /// The same answer as YAML
    Yaml,
    /// The same answer as JSON
    Json,
}

/// `value` in `format`; `text` makes the readable form, only when asked.
pub fn render<T: Serialize>(
    format: Format,
    value: &T,
    text: impl FnOnce() -> String,
) -> Result<String> {
    Ok(match format {
        Format::Text => text(),
        Format::Yaml => serde_yaml::to_string(value)?,
        Format::Json => serde_json::to_string_pretty(value)
            .map_err(|e| IterError::CommandFailed(e.to_string()))?,
    })
}

/// [`render`], printed with exactly one newline at the end.
pub fn emit<T: Serialize>(format: Format, value: &T, text: impl FnOnce() -> String) -> Result<()> {
    println!("{}", render(format, value, text)?.trim_end());
    Ok(())
}

/// Set by a command asked for `-f json`: its error is printed as JSON too.
static JSON_ERRORS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From now on an error is printed as `{"error": ..., "field": ...}` (see [`report_error`]).
pub fn errors_as_json() {
    JSON_ERRORS.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The flag of a task field an error names (`github_issue` is `--issue`).
fn flag_of(field: &str) -> String {
    match field {
        "github_issue" => "--issue".to_string(),
        field => format!("--{}", field.replace('_', "-")),
    }
}

/// The field an error is about, if it is about one.
fn field_of(error: &IterError) -> Option<&'static str> {
    match error {
        IterError::InvalidField { field, .. } => Some(field),
        IterError::InvalidStatus(_) => Some("status"),
        IterError::EmptyName(_) => Some("name"),
        _ => None,
    }
}

/// What an error says; a value that does not parse starts with its flag (`--duration: ...`).
pub fn error_text(error: &IterError) -> String {
    match error {
        IterError::InvalidField { field, message } => format!("{}: {message}", flag_of(field)),
        IterError::DuplicateTitle { .. } => format!("{error} with --duplicate"),
        _ => error.to_string(),
    }
}

/// Prints the error that ends the command on standard error: `error: <text>`, or after
/// [`errors_as_json`] `{"error": <text>, "field": <field or null>}`.
pub fn report_error(error: &IterError) {
    if JSON_ERRORS.load(std::sync::atomic::Ordering::Relaxed) {
        eprintln!(
            "{}",
            serde_json::json!({"error": error_text(error), "field": field_of(error)})
        );
    } else {
        eprintln!("error: {}", error_text(error));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_error_names_its_flag() {
        let error = IterError::InvalidField {
            field: "github_issue",
            message: "bad".into(),
        };
        assert_eq!(error_text(&error), "--issue: bad");
        let error = IterError::InvalidField {
            field: "start_time",
            message: "bad".into(),
        };
        assert_eq!(error_text(&error), "--start-time: bad");
        assert_eq!(field_of(&error), Some("start_time"));
    }

    #[test]
    fn the_same_value_in_each_format() {
        let v = serde_json::json!({ "a": 1 });
        assert_eq!(render(Format::Text, &v, || "one".into()).unwrap(), "one");
        assert_eq!(
            render(Format::Yaml, &v, || unreachable!()).unwrap(),
            "a: 1\n"
        );
        assert_eq!(
            render(Format::Json, &v, || unreachable!()).unwrap(),
            "{\n  \"a\": 1\n}"
        );
    }
}
