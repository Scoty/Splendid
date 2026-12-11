//! Unwanted apps, the launcher's side: apps that sell the TV's internet connection or mine
//! crypto on it. The root helper finds and removes them (helper/src/unwanted.rs; rules and shapes
//! in `splendid_protocol::unwanted`) and publishes what it found in `unwanted.json` in the run
//! directory. The launcher reads that only while the setup's check or Settings › System ›
//! Privacy shows, asks for a fresh look when either opens, and hands the person's removals over
//! in its inbox (`inbox/unwanted`). Nothing is removed without two presses of OK on that app.
use crate::state::{Effect, State, Target};
use splendid_protocol::unwanted::{Board, Found, Removed, Request};
use std::path::Path;
use std::time::{Duration, Instant};

/// The board, in the run directory.
const BOARD: &str = "unwanted.json";
/// The request, in the launcher's inbox.
const REQUEST: &str = "inbox/unwanted";
/// "Checking…" turns into "couldn't check" after this long without an answer.
pub const ANSWER_TIME: Duration = Duration::from_secs(12);
/// A second OK within this long removes; later, it asks again.
const CONFIRM_TIME: Duration = Duration::from_secs(10);

/// A row of the check.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// Remove every app found (shown with two or more).
    All(usize),
    App(Found),
    /// Removed while the check showed.
    Removed(Removed),
}

pub fn read(run: &Path) -> Option<Board> {
    let bytes = std::fs::read(run.join(BOARD)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Hands a request to the helper. False when there is no helper to ask.
pub fn send(run: Option<&Path>, request: &Request) -> bool {
    let Some(run) = run else { return false };
    let Ok(text) = serde_json::to_string(request) else {
        return false;
    };
    run.join("supervisor.pid").exists()
        && crate::safety_link::write_inbox(&run.join(REQUEST), &text).is_ok()
}

impl State {
    /// The check shows now: the setup's step, or the Privacy page.
    pub fn unwanted_shown(&self) -> bool {
        let step = self
            .setup
            .as_ref()
            .is_some_and(|s| s.step == crate::setup::Step::Unwanted);
        let page = self.page == crate::state::Page::Settings
            && self.settings_level == crate::state::SettingsLevel::Privacy;
        step || page
    }

    /// The check's rows: Remove all (two or more found; it counts the ones not on their way
    /// out, so the rows stay put while they go), each app found, then the ones removed since it
    /// opened.
    pub fn unwanted_rows(&self) -> Vec<Row> {
        let Some(board) = self.unwanted.as_ref() else {
            return vec![];
        };
        let mut rows = vec![];
        let waiting = board
            .apps
            .iter()
            .filter(|a| !self.unwanted_removing(a))
            .count();
        if board.apps.len() >= 2 {
            rows.push(Row::All(waiting));
        }
        rows.extend(board.apps.iter().cloned().map(Row::App));
        rows.extend(
            board
                .removed
                .iter()
                .filter(|r| self.unwanted_asked.iter().any(|(id, _)| id == &r.id))
                .filter(|r| !board.apps.iter().any(|a| a.id == r.id))
                .cloned()
                .map(Row::Removed),
        );
        rows
    }

    /// The row waiting for its second OK.
    pub fn unwanted_confirming(&self, row: &Row) -> bool {
        let Some((key, at)) = &self.unwanted_confirm else {
            return false;
        };
        at.elapsed() < CONFIRM_TIME
            && match row {
                Row::All(_) => key == "*",
                Row::App(app) => key == &app.id,
                Row::Removed(_) => false,
            }
    }

    /// OK on a row of the check: the first press asks, the second removes.
    pub fn unwanted_activate(&mut self, index: usize) -> Vec<Effect> {
        let Some(row) = self.unwanted_rows().into_iter().nth(index) else {
            return vec![];
        };
        self.dirty = true;
        let ids: Vec<String> = match &row {
            Row::All(_) => self
                .unwanted
                .iter()
                .flat_map(|b| b.apps.iter())
                .filter(|a| !self.unwanted_removing(a))
                .map(|a| a.id.clone())
                .collect(),
            Row::App(app) if !self.unwanted_removing(app) => vec![app.id.clone()],
            _ => return vec![],
        };
        if ids.is_empty() {
            return vec![];
        }
        if !self.unwanted_confirming(&row) {
            let key = match &row {
                Row::All(_) => "*".to_owned(),
                _ => ids[0].clone(),
            };
            self.unwanted_confirm = Some((key, Instant::now()));
            return vec![];
        }
        self.unwanted_confirm = None;
        // Shown as removing at once; the helper's board follows.
        if let Some(board) = self.unwanted.as_mut() {
            for app in &mut board.apps {
                if ids.contains(&app.id) {
                    app.error = None;
                }
            }
        }
        let now = Instant::now();
        self.unwanted_asked.retain(|(id, _)| !ids.contains(id));
        self.unwanted_asked
            .extend(ids.iter().map(|id| (id.clone(), now)));
        vec![Effect::Unwanted(Request {
            remove: ids,
            scan: false,
        })]
    }

    /// The check opened: nothing left from the last time (the tick asks for a fresh look).
    pub fn unwanted_opened(&mut self) -> Vec<Effect> {
        self.unwanted_confirm = None;
        self.unwanted_asked.clear();
        vec![]
    }

    /// Being removed: the helper says so, or the person just asked and it has not answered yet.
    pub fn unwanted_removing(&self, app: &Found) -> bool {
        app.removing
            || (app.error.is_none()
                && self
                    .unwanted_asked
                    .iter()
                    .any(|(id, at)| id == &app.id && at.elapsed() < Duration::from_secs(5)))
    }

    /// No helper answered the request in time.
    pub fn unwanted_unanswered(&self) -> bool {
        self.unwanted.is_none()
            && self
                .unwanted_asked_at
                .is_some_and(|at| at.elapsed() >= ANSWER_TIME)
    }
}

/// While the check shows, the helper's board every second (closed, nothing is read). True when
/// an app the person removed has gone, so the app list is read again.
pub fn tick(state: &mut State, run: Option<&Path>, at: &mut Option<Instant>) -> bool {
    if !state.unwanted_shown() {
        *at = None;
        return false;
    }
    if at.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
        return false;
    }
    let first = at.is_none();
    *at = Some(Instant::now());
    // A question left unanswered goes.
    if state
        .unwanted_confirm
        .as_ref()
        .is_some_and(|(_, since)| since.elapsed() >= CONFIRM_TIME)
    {
        state.unwanted_confirm = None;
        state.dirty = true;
    }
    if first {
        state.unwanted_scan_sent = false;
        state.unwanted_asked_at = Some(Instant::now());
    }
    // Just shown: a fresh look (the helper re-reads only what changed). Asked again each second
    // until a helper takes it: right after Splendid became Home, the setup's privacy step can
    // show before the supervisor that the takeover started is running.
    if !state.unwanted_scan_sent {
        let scan = Request {
            remove: vec![],
            scan: true,
        };
        state.unwanted_scan_sent = send(run, &scan);
        if state.unwanted_scan_sent && !first {
            // Its answer is waited for from now.
            state.unwanted_asked_at = Some(Instant::now());
            eprintln!("Splendid unwanted apps: the helper runs now; asked it for a look");
        }
    }
    let Some(board) = run.and_then(read) else {
        // "Checking…" turns into "couldn't check" by itself.
        if state.unwanted_unanswered() {
            state.dirty = true;
        }
        return false;
    };
    if Some(&board) == state.unwanted.as_ref() && !first {
        return false;
    }
    let gone = |b: &Board, id: &str| !b.apps.iter().any(|a| a.id == id);
    let removed_now = state.unwanted_asked.iter().any(|(id, _)| {
        gone(&board, id) && state.unwanted.as_ref().is_some_and(|old| !gone(old, id))
    });
    let first_answer = state.unwanted.is_none();
    // Focus stays on the same app (or Remove all) as rows come and go.
    let focused = match state.focus {
        Target::SetupUnwanted(index) => Some((index, state.unwanted_rows().get(index).map(key))),
        _ => None,
    };
    state.unwanted = Some(board);
    state.dirty = true;
    if let Some((index, was)) = focused {
        let rows = state.unwanted_rows();
        state.focus = match rows.iter().position(|r| Some(key(r)) == was) {
            Some(at) => Target::SetupUnwanted(at),
            None if rows.is_empty() => Target::SetupBlock,
            None => Target::SetupUnwanted(index.min(rows.len() - 1)),
        };
    }
    // The setup's first look finds apps while focus still waits where the step put it: the
    // apps come first, so focus moves to them.
    let waiting = matches!(state.focus, Target::SetupBlock | Target::SetupNext);
    let on_step = state
        .setup
        .as_ref()
        .is_some_and(|s| s.step == crate::setup::Step::Unwanted);
    if first_answer && waiting && on_step && !state.unwanted_rows().is_empty() {
        state.setup_focus(Target::SetupUnwanted(0));
    }
    removed_now
}

/// What a row is about: an app id, or `*` for Remove all.
fn key(row: &Row) -> String {
    match row {
        Row::All(_) => "*".into(),
        Row::App(app) => app.id.clone(),
        Row::Removed(removed) => removed.id.clone(),
    }
}

/// Settings › System › Privacy, "Found on this TV": its value.
pub fn found_value(state: &State) -> String {
    match state.unwanted.as_ref() {
        None if state.unwanted_unanswered() => "Couldn't check".into(),
        None => "Checking…".into(),
        Some(board) => match board.apps.as_slice() {
            [] => "None".into(),
            [one] => one.title.clone(),
            apps => format!("{} apps", apps.len()),
        },
    }
}

/// … and the line under it.
pub fn found_note(state: &State) -> Option<String> {
    let board = state.unwanted.as_ref()?;
    if board.apps.is_empty() {
        let last = board.removed.first().map(|r| {
            let how = if r.blocked {
                "blocked as it installed"
            } else {
                "removed"
            };
            format!(" · {} {how}", r.title)
        });
        return Some(format!(
            "{} apps checked{}",
            board.checked,
            last.unwrap_or_default()
        ));
    }
    let names: Vec<&str> = board.apps.iter().map(|a| a.title.as_str()).collect();
    let what = splendid_protocol::unwanted::what(
        &board
            .apps
            .iter()
            .flat_map(|a| a.families.iter().cloned())
            .collect::<Vec<_>>(),
    );
    Some(format!("{}: {what} · OK to review", names.join(", ")))
}
