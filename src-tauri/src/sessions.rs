//! Claude Code sessions, read from its registry. The format is undocumented: everything that depends on it is here
//! and in `remote.py`.

use serde::Deserialize;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    /// Display name of the host, empty for this PC.
    pub host: String,
    /// `user@address` for ssh, `None` for this PC.
    pub target: Option<String>,
    pub pid: u32,
    pub sid: String,
    pub name: String,
    pub status: String,
    /// Time since the last activity, measured with the clock of the host itself.
    pub age_ms: u64,
    /// On a remote host: the title tmux gives to the terminal that shows this session, and whether it shows it now.
    pub title: String,
    pub shown: bool,
}

/// Allowlist: in any other state (permission prompt, unknown) the session must be answered by hand.
pub fn can_receive(status: &str) -> bool {
    matches!(status, "idle" | "busy" | IDLE_WITH_A_COMMAND)
}

/// Claude has finished its answer, but a command it started still runs in the background.
const IDLE_WITH_A_COMMAND: &str = "shell";

/// What the user dictates into the terminal in front of them, as they would type it. Not into a permission prompt, where
/// a digit or a letter is an approval; an answer to a question of Claude is welcome.
pub fn can_be_typed_in(status: &str) -> bool {
    can_receive(status) || status == ASKING
}

/// Claude has a question for the user; a plan to approve counts as a permission. Same rule in `remote.py`.
const ASKING: &str = "asking";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub pid: u32,
    pub session_id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub waiting_for: Option<String>,
    #[serde(default)]
    pub prompted_at: Option<u64>,
    #[serde(default)]
    pub status_updated_at: Option<u64>,
}

impl Entry {
    pub fn state(&self) -> String {
        if self.status == "waiting" && self.waiting_for.as_deref() == Some("input needed") {
            ASKING.into()
        } else {
            self.status.clone()
        }
    }
}

fn registry() -> Option<PathBuf> {
    Some(std::env::home_dir()?.join(".claude").join("sessions"))
}

/// The registry entry of a local session, if its process is still Claude.
pub fn read_local(pid: u32) -> Option<Entry> {
    let entry: Entry = serde_json::from_slice(&std::fs::read(registry()?.join(format!("{pid}.json"))).ok()?).ok()?;
    (entry.pid == pid && crate::win::process_name(pid)?.eq_ignore_ascii_case("claude.exe")).then_some(entry)
}

pub fn list_local() -> Vec<Session> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let Some(files) = registry().and_then(|dir| std::fs::read_dir(dir).ok()) else {
        return Vec::new();
    };
    files
        .flatten()
        .filter_map(|f| f.file_name().to_str()?.strip_suffix(".json")?.parse().ok())
        .filter_map(read_local)
        .filter(|e| e.kind == "interactive")
        .map(|e| Session {
            host: String::new(),
            target: None,
            pid: e.pid,
            age_ms: now.saturating_sub(e.prompted_at.max(e.status_updated_at).unwrap_or(0)),
            name: display_name(&e),
            status: e.state(),
            sid: e.session_id,
            title: String::new(),
            shown: false,
        })
        .collect()
}

fn display_name(e: &Entry) -> String {
    let name = e.name.as_deref().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        e.cwd.rsplit(['/', '\\']).next().unwrap_or("").to_owned()
    } else {
        name
    }
}

/// Parses the answer of `remote.py list`. `None` when the host did not answer properly.
pub fn parse_remote(host: &str, target: &str, answer: &str) -> Option<Vec<Session>> {
    let mut lines = answer.lines();
    if lines.next()?.trim() != "OK" || lines.next_back()?.trim() != "END" {
        return None;
    }
    let parse = |line: &str| {
        let mut f = line.splitn(7, '\t');
        Some(Session {
            host: host.to_owned(),
            target: Some(target.to_owned()),
            pid: f.next()?.parse().ok()?,
            sid: f.next()?.to_owned(),
            status: f.next()?.to_owned(),
            age_ms: f.next()?.parse().ok()?,
            shown: f.next()? == "1",
            title: f.next()?.to_owned(),
            name: f.next()?.trim().chars().take(120).collect(),
        })
    };
    Some(lines.filter_map(parse).take(50).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_answer_is_parsed_and_broken_lines_are_skipped() {
        let list = parse_remote("L", "u@h", "OK\n12\tabc\tidle\t500\t1\tL:é\tMon projet é\nbroken\nEND\n").unwrap();
        assert_eq!(
            (list.len(), list[0].pid, list[0].age_ms, list[0].name.as_str()),
            (1, 12, 500, "Mon projet é")
        );
        assert!(list[0].shown && list[0].title == "L:é");
        assert_eq!(parse_remote("L", "u@h", "OK\n12\tabc\tidle\t500\t1\tL:é\tA\n"), None, "cut off");
        assert_eq!(parse_remote("L", "u@h", "OK\nEND\n"), Some(Vec::new()));
        assert_eq!(parse_remote("L", "u@h", ""), None);
        assert_eq!(parse_remote("L", "u@h", "Traceback"), None);
    }

    #[test]
    fn a_pending_permission_or_an_unknown_state_never_receives() {
        assert!(can_receive("idle") && can_receive("busy") && can_receive("shell"));
        assert!(!can_receive("waiting") && !can_receive("") && !can_receive("unheard of"));
        for (waiting_for, typed) in [
            (Some("input needed"), true),
            (Some("permission prompt"), false),
            (Some("something new"), false),
            (None, false),
        ] {
            let entry = serde_json::json!({"pid": 1, "sessionId": "a", "status": "waiting", "waitingFor": waiting_for});
            let state = serde_json::from_value::<Entry>(entry).unwrap().state();
            assert!(!can_receive(&state) && can_be_typed_in(&state) == typed, "{waiting_for:?}");
        }
        assert!(can_be_typed_in("shell") && !can_be_typed_in("") && !can_be_typed_in("unheard of"));
    }
}
