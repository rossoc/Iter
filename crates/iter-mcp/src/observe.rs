//! Observing: `watch` and `resources/subscribe`, with no polling.
//!
//! One thread listens on the core's bus (the events are iter's own writes, beside `iter.db`). Each
//! event names a task: every scope that is watched or subscribed reads that task again, and the
//! changes are there for the next `watch` of the scope (which waits on a condition, with its own
//! timeout, for them) and are pushed to the scope's subscription. The listener starts with the
//! first watch or subscription.

use crate::rpc::{Ctx, Out};
use iter_core::bus::{self, Listener};
use iter_core::observe::{self, Change, Scope, Snap};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// What one scope keeps.
struct Entry {
    /// What the scope holds now, kept up to date by the events.
    held: BTreeMap<i64, Snap>,
    /// What the last `watch` of the scope reported: the next one tells what moved since.
    reported: BTreeMap<i64, Snap>,
    /// A `watch` has taken its baseline.
    watched: bool,
    /// The uri a change is pushed under, while subscribed.
    subscribed: Option<String>,
}

struct Listening {
    /// Reads what the events name; its connection stays open, and sees what others commit.
    app: iter_core::app::App,
    listener: Arc<Listener>,
}

#[derive(Default)]
struct State {
    listening: Option<Listening>,
    entries: HashMap<Scope, Entry>,
    closed: bool,
}

struct Inner {
    ctx: Ctx,
    out: Out,
    state: Mutex<State>,
    changed: Condvar,
    thread: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Clone)]
pub(crate) struct Observer(Arc<Inner>);

impl Observer {
    pub(crate) fn new(ctx: Ctx, out: Out) -> Observer {
        Observer(Arc::new(Inner {
            ctx,
            out,
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            thread: Mutex::new(None),
        }))
    }

    /// What changed in `scope` since the last `watch` of it, waiting up to `wait` when nothing
    /// has. The first `watch` of a scope takes its baseline (and then waits like any other).
    pub(crate) fn watch(&self, scope: Scope, wait: Duration) -> Result<Vec<Change>, String> {
        let inner = &self.0;
        let deadline = Instant::now() + wait;
        let mut state = inner.lock();
        inner.start(&mut state)?;
        inner.entry(&mut state, &scope)?.watched = true;
        loop {
            if let Some(entry) = state.entries.get_mut(&scope) {
                let changes = observe::diff(&entry.reported, &entry.held);
                if !changes.is_empty() {
                    entry.reported = entry.held.clone();
                    return Ok(changes);
                }
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if state.closed || left.is_zero() {
                return Ok(Vec::new());
            }
            state = inner
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// Pushes `notifications/resources/updated {uri}` when something in `scope` changes.
    pub(crate) fn subscribe(&self, scope: Scope, uri: &str) -> Result<(), String> {
        let inner = &self.0;
        let mut state = inner.lock();
        inner.start(&mut state)?;
        inner.entry(&mut state, &scope)?.subscribed = Some(uri.to_string());
        Ok(())
    }

    pub(crate) fn unsubscribe(&self, scope: &Scope) {
        let mut state = self.0.lock();
        if let Some(entry) = state.entries.get_mut(scope) {
            entry.subscribed = None;
            if !entry.watched {
                state.entries.remove(scope);
            }
        }
    }

    /// Ends the waits and the listener: the client is gone.
    pub(crate) fn stop(&self) {
        let inner = &self.0;
        {
            let mut state = inner.lock();
            state.closed = true;
            if let Some(listening) = &state.listening {
                listening.listener.wake();
            }
        }
        inner.changed.notify_all();
        let thread = inner
            .thread
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Binds the listener on the bus folder beside the database, once, then reads the events on a
    /// thread of its own. The listener is bound before any snapshot is taken, so nothing falls
    /// between the two.
    fn start(self: &Arc<Self>, state: &mut State) -> Result<(), String> {
        if state.listening.is_some() {
            return Ok(());
        }
        let app = self.ctx.app().map_err(|e| e.to_string())?;
        let file = app
            .db
            .path()
            .ok_or("the database is not a file: there is no bus to listen on")?;
        let listener = Arc::new(
            Listener::bind(&bus::dir_of(&file))
                .map_err(|e| format!("cannot listen on the bus: {e}"))?,
        );
        let inner = self.clone();
        let heard = listener.clone();
        let thread = std::thread::spawn(move || {
            while let Some(task) = heard.recv() {
                // 0 is the wake-up of `stop`, never a task
                if task <= 0 {
                    break;
                }
                let mut state = inner.lock();
                if state.closed {
                    break;
                }
                inner.event(&mut state, task);
            }
        });
        *self.thread.lock().unwrap_or_else(|e| e.into_inner()) = Some(thread);
        state.listening = Some(Listening { app, listener });
        Ok(())
    }

    /// The entry of `scope`, its baseline taken now when it has none; an unknown scope is an error.
    fn entry<'a>(&self, state: &'a mut State, scope: &Scope) -> Result<&'a mut Entry, String> {
        if !state.entries.contains_key(scope) {
            let listening = state.listening.as_ref().ok_or("not listening")?;
            let mux = self.ctx.mux();
            let held =
                observe::snapshot(&listening.app.db, &*mux, scope).map_err(|e| e.to_string())?;
            state.entries.insert(
                scope.clone(),
                Entry {
                    reported: held.clone(),
                    held,
                    watched: false,
                    subscribed: None,
                },
            );
        }
        Ok(state.entries.get_mut(scope).expect("just made"))
    }

    /// A write named `task`: every scope reads it again, tells its subscription what moved, and
    /// wakes the watches.
    fn event(&self, state: &mut State, task: i64) {
        let State {
            listening, entries, ..
        } = state;
        let Some(listening) = listening else { return };
        let mux = self.ctx.mux();
        for (scope, entry) in entries.iter_mut() {
            let before = entry.held.get(&task).cloned();
            if observe::refresh(&listening.app.db, &*mux, scope, &mut entry.held, task).is_err() {
                continue;
            }
            if before.as_ref() != entry.held.get(&task)
                && let Some(uri) = &entry.subscribed
            {
                self.out
                    .notify("notifications/resources/updated", json!({"uri": uri}));
            }
        }
        self.changed.notify_all();
    }
}

/// A change as `watch` gives it.
pub(crate) fn change_json(change: &Change) -> Value {
    let state = |s: &Option<iter_core::models::TaskState>| s.map(|s| s.as_str());
    let plan = |p: &Option<iter_core::agent::plan::Progress>| {
        p.as_ref().and_then(|p| serde_json::to_value(p).ok())
    };
    match change {
        Change::State { task, from, to } => {
            json!({"kind": "state", "task": task, "from": state(from), "to": state(to)})
        }
        Change::Run {
            task,
            run,
            from,
            to,
        } => json!({"kind": "run", "task": task, "run": run, "from": from, "to": to}),
        Change::Plan { task, from, to } => {
            json!({"kind": "plan", "task": task, "from": plan(from), "to": plan(to)})
        }
    }
}
