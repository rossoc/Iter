//! A conversation's transcript: `<transcripts dir>/YYYY-MM-DD/HHMM.md`, a heading, the session id
//! of the voice agent as a comment under it (`<!-- session: <id> -->`), then one timestamped line
//! per thing said: `- HH:MM:SS text` for the user, `- HH:MM:SS **iter:** text` for the agent.
//! Announcements and the closing question never come here. Files written before replies existed
//! (the user's lines only, no session) read the same way.

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use std::io::Write;
use std::path::{Path, PathBuf};

/// What marks a reply of the agent's after the time.
const ITER: &str = "**iter:** ";

/// The file of a conversation that began at `start`.
pub fn path_for(dir: &Path, start: NaiveDateTime) -> PathBuf {
    dir.join(start.format("%Y-%m-%d").to_string())
        .join(format!("{}.md", start.format("%H%M")))
}

/// The words on one line, whitespace collapsed.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One turn of the user's: `- HH:MM:SS text`, the text on one line.
pub fn line(at: NaiveDateTime, text: &str) -> String {
    format!("- {} {}\n", at.format("%H:%M:%S"), one_line(text))
}

/// One reply of the agent's: `- HH:MM:SS **iter:** text`, the text on one line.
pub fn reply_line(at: NaiveDateTime, text: &str) -> String {
    format!("- {} {ITER}{}\n", at.format("%H:%M:%S"), one_line(text))
}

fn heading(start: NaiveDateTime) -> String {
    format!("# {}\n\n", start.format("%Y-%m-%d %H:%M"))
}

fn session_comment(id: &str) -> String {
    format!("<!-- session: {id} -->\n\n")
}

pub struct Transcript {
    path: PathBuf,
    start: NaiveDateTime,
    turns: usize,
    /// The session to write under the heading, and whether the file has it.
    session: Option<String>,
    session_written: bool,
}

impl Transcript {
    /// The transcript of a conversation that began at `start`; nothing is written yet. Its file
    /// is the first free one of `HHMM.md`, `HHMM-2.md`, `HHMM-3.md`...: each conversation has a
    /// file of its own, also when two begin in the same minute.
    pub fn new(dir: &Path, start: NaiveDateTime) -> Self {
        let plain = path_for(dir, start);
        let mut path = plain.clone();
        let mut n = 2;
        while path.exists() {
            path = plain.with_file_name(format!("{}-{n}.md", start.format("%H%M")));
            n += 1;
        }
        Transcript {
            path,
            start,
            turns: 0,
            session: None,
            session_written: false,
        }
    }

    /// A conversation already on disk, to go on writing: `conversation`'s file, its session
    /// kept. Its turns count from zero.
    pub fn resume(conversation: &Conversation) -> Self {
        Transcript {
            path: conversation.path.clone(),
            start: conversation.started,
            turns: 0,
            session: conversation.session.clone(),
            session_written: conversation.session.is_some(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The user's turns this transcript wrote (replies are not turns).
    pub fn turns(&self) -> usize {
        self.turns
    }

    /// Appends a turn of the user's; an empty one is not written. The first line makes the
    /// folder and the file, under its heading.
    pub fn append(&mut self, at: NaiveDateTime, text: &str) -> std::io::Result<()> {
        if text.trim().is_empty() {
            return Ok(());
        }
        self.write(&line(at, text))?;
        self.turns += 1;
        Ok(())
    }

    /// Appends a reply of the agent's; an empty one is not written.
    pub fn reply(&mut self, at: NaiveDateTime, text: &str) -> std::io::Result<()> {
        if text.trim().is_empty() {
            return Ok(());
        }
        self.write(&reply_line(at, text))
    }

    /// Puts the session id under the heading, once: now if the file exists, else with its
    /// first line (a session alone makes no file). A second call changes nothing.
    pub fn set_session(&mut self, id: &str) -> std::io::Result<()> {
        if self.session.is_some() {
            return Ok(());
        }
        self.session = Some(id.to_string());
        let Ok(text) = std::fs::read_to_string(&self.path) else {
            return Ok(());
        };
        if text.is_empty() {
            return Ok(());
        }
        let head = heading(self.start);
        let body = text.strip_prefix(&head).unwrap_or(&text);
        std::fs::write(&self.path, format!("{head}{}{body}", session_comment(id)))?;
        self.session_written = true;
        Ok(())
    }

    fn write(&mut self, text: &str) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        let mut out = String::new();
        if file.metadata()?.len() == 0 {
            out.push_str(&heading(self.start));
            if let Some(id) = &self.session {
                out.push_str(&session_comment(id));
                self.session_written = true;
            }
        }
        out.push_str(text);
        file.write_all(out.as_bytes())
    }
}

/// Who said a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    User,
    Iter,
}

/// One line of a transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub at: NaiveTime,
    pub who: Who,
    pub text: String,
}

/// A transcript read back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    /// The minute in the heading.
    pub started: Option<NaiveDateTime>,
    pub session: Option<String>,
    pub lines: Vec<Said>,
}

/// Reads a transcript's text: the heading, the session comment and the lines; anything else is
/// skipped.
pub fn parse(text: &str) -> Parsed {
    let mut parsed = Parsed::default();
    for raw in text.lines() {
        let l = raw.trim_end();
        if let Some(rest) = l.strip_prefix("# ") {
            if parsed.started.is_none() {
                parsed.started = NaiveDateTime::parse_from_str(rest.trim(), "%Y-%m-%d %H:%M").ok();
            }
        } else if let Some(rest) = l
            .strip_prefix("<!-- session:")
            .and_then(|r| r.strip_suffix("-->"))
        {
            let id = rest.trim();
            if parsed.session.is_none() && !id.is_empty() {
                parsed.session = Some(id.to_string());
            }
        } else if let Some(said) = said(l) {
            parsed.lines.push(said);
        }
    }
    parsed
}

/// `- HH:MM:SS text` or `- HH:MM:SS **iter:** text`.
fn said(l: &str) -> Option<Said> {
    let rest = l.strip_prefix("- ")?;
    let (time, text) = rest.split_once(' ')?;
    let at = NaiveTime::parse_from_str(time, "%H:%M:%S").ok()?;
    let (who, text) = match text.strip_prefix(ITER) {
        Some(reply) => (Who::Iter, reply),
        None => (Who::User, text),
    };
    Some(Said {
        at,
        who,
        text: text.trim().to_string(),
    })
}

/// A conversation found in the transcripts folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversation {
    /// `YYYY-MM-DD/HHMM` or `YYYY-MM-DD/HHMM-n`: its file, relative, without `.md`.
    pub id: String,
    pub path: PathBuf,
    pub started: NaiveDateTime,
    pub session: Option<String>,
    pub lines: Vec<Said>,
}

impl Conversation {
    /// When its last line was said (the start with none); a line earlier in the day than the
    /// start was said after midnight.
    pub fn last_at(&self) -> NaiveDateTime {
        let Some(last) = self.lines.last() else {
            return self.started;
        };
        let at = self.started.date().and_time(last.at);
        match at < self.started {
            true => at + chrono::Duration::days(1),
            false => at,
        }
    }
}

/// A page of the history, newest first; `before` is the cursor of the next, older page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub conversations: Vec<Conversation>,
    pub before: Option<String>,
}

/// Where a conversation sorts: its day, its minute, its `-n` (1 for the plain file).
type Key = (NaiveDate, NaiveTime, u32);

/// The key of an id `YYYY-MM-DD/HHMM[-n]`.
fn key_of(id: &str) -> Option<Key> {
    let (day, file) = id.split_once('/')?;
    let day = NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    let (minute, n) = match file.split_once('-') {
        Some((minute, n)) => (minute, n.parse::<u32>().ok().filter(|n| *n >= 2)?),
        None => (file, 1),
    };
    if minute.len() != 4 || !minute.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let minute = NaiveTime::parse_from_str(minute, "%H%M").ok()?;
    Some((day, minute, n))
}

/// Every transcript's key and id, newest first. A missing folder has none.
fn all(dir: &Path) -> std::io::Result<Vec<(Key, String)>> {
    let mut found = Vec::new();
    let days = match std::fs::read_dir(dir) {
        Ok(days) => days,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(found),
        Err(e) => return Err(e),
    };
    for day in days.flatten() {
        let Some(day_name) = day.file_name().to_str().map(String::from) else {
            continue;
        };
        if NaiveDate::parse_from_str(&day_name, "%Y-%m-%d").is_err() || !day.path().is_dir() {
            continue;
        }
        for file in std::fs::read_dir(day.path())?.flatten() {
            let Some(name) = file.file_name().to_str().map(String::from) else {
                continue;
            };
            let Some(stem) = name.strip_suffix(".md") else {
                continue;
            };
            let id = format!("{day_name}/{stem}");
            if let Some(key) = key_of(&id) {
                found.push((key, id));
            }
        }
    }
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    Ok(found)
}

/// Reads the conversation `id` of `dir`.
fn read(dir: &Path, key: Key, id: &str) -> std::io::Result<Conversation> {
    let path = dir.join(format!("{id}.md"));
    let parsed = parse(&std::fs::read_to_string(&path)?);
    Ok(Conversation {
        id: id.to_string(),
        path,
        started: key.0.and_time(key.1),
        session: parsed.session,
        lines: parsed.lines,
    })
}

/// The conversations of `dir` newest first, at most `limit`, older than the cursor `before` (an
/// id) when given; the page's `before` is the cursor of the next page, `None` on the last one.
pub fn history(dir: &Path, before: Option<&str>, limit: usize) -> std::io::Result<Page> {
    let cursor = before.and_then(key_of);
    let mut older = all(dir)?
        .into_iter()
        .filter(|(key, _)| cursor.is_none_or(|c| *key < c))
        .peekable();
    let mut conversations = Vec::new();
    while conversations.len() < limit {
        let Some((key, id)) = older.next() else {
            break;
        };
        conversations.push(read(dir, key, &id)?);
    }
    let before = match older.peek() {
        Some(_) => conversations.last().map(|c| c.id.clone()),
        None => None,
    };
    Ok(Page {
        conversations,
        before,
    })
}

/// The days of `dir` that have transcripts, newest first, each with how many it holds. A
/// missing folder has none.
pub fn days(dir: &Path) -> std::io::Result<Vec<(NaiveDate, usize)>> {
    let mut found: Vec<(NaiveDate, usize)> = Vec::new();
    for ((date, _, _), _) in all(dir)? {
        match found.last_mut() {
            Some((d, n)) if *d == date => *n += 1,
            _ => found.push((date, 1)),
        }
    }
    Ok(found)
}

/// The conversations of `dir` on `date`, oldest first; none (not an error) when nobody spoke
/// that day.
pub fn day(dir: &Path, date: NaiveDate) -> std::io::Result<Vec<Conversation>> {
    let mut conversations = Vec::new();
    for (key, id) in all(dir)?.into_iter().rev().filter(|(k, _)| k.0 == date) {
        conversations.push(read(dir, key, &id)?);
    }
    Ok(conversations)
}

/// The cursor of the page newer than the one [`history`] gives for `before` (pages of `limit`):
/// `None` when that newer page is the newest one (no cursor).
pub fn newer(dir: &Path, before: &str, limit: usize) -> std::io::Result<Option<String>> {
    let Some(cursor) = key_of(before) else {
        return Ok(None);
    };
    let all = all(dir)?;
    let at = all.iter().take_while(|(key, _)| *key >= cursor).count();
    Ok(match at.checked_sub(limit + 1) {
        Some(i) => all.get(i).map(|(_, id)| id.clone()),
        None => None,
    })
}

/// The newest conversation of `dir`, if any.
pub fn latest(dir: &Path) -> std::io::Result<Option<Conversation>> {
    Ok(history(dir, None, 1)?.conversations.into_iter().next())
}
