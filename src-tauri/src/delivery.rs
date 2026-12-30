//! Delivers a message to a session, on this PC or through ssh. The input box is read on screen before writing and again
//! before validating, so that only the dictated phrase can leave, and never into a question or a shell.

use crate::config::Remote;
use crate::prompt;
use crate::sessions::{Session, can_receive, parse_remote, read_local};
use crate::win::Console;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const REMOTE_SCRIPT: &str = include_str!("remote.py");
const MAX_ANSWER: u64 = 256 * 1024;
pub const HELPER_FLAG: &str = "--deliver";
/// Printed just before the first key: without a result after it, nobody knows what was written.
const WRITING: &str = "writing";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Sent,
    /// Claude is working: it reads the message afterwards.
    Queued,
    /// Typed and validated, but Claude did not confirm in time.
    Unconfirmed,
    /// Typed but not validated: the box did not hold exactly the phrase.
    Typed,
    /// The session waits for an answer or shows something else than its input box; nothing was written.
    Blocked,
    /// The box already holds a draft; nothing was written.
    Draft,
    Gone,
    /// It runs as administrator, where Windows lets nothing write.
    Above,
    /// In the input box of the Claude app, for the user to send.
    Opened,
    /// Same, but the text is too long for that: it is copied, for the user to paste.
    Pasted,
    Failed,
    /// Cut off after the writing started.
    Unknown,
}

#[derive(Serialize, Deserialize)]
struct Order {
    pid: u32,
    sid: String,
    text: String,
}

pub fn send(session: &Session, text: &str) -> Outcome {
    if session.target.is_none() && crate::win::is_above(session.pid) {
        return Outcome::Above;
    }
    let answer = match &session.target {
        None => send_local(session, text),
        Some(target) => send_remote(target, session, text),
    };
    outcome(&answer.unwrap_or_default())
}

fn outcome(answer: &str) -> Outcome {
    let last = answer.lines().last().unwrap_or("").trim();
    let cut_off = if answer.lines().any(|l| l.trim() == WRITING) {
        Outcome::Unknown
    } else {
        Outcome::Failed
    };
    serde_json::from_value(last.into()).unwrap_or(cut_off)
}

fn send_local(session: &Session, text: &str) -> Option<String> {
    let order = serde_json::to_string(&Order {
        pid: session.pid,
        sid: session.sid.clone(),
        text: text.to_owned(),
    })
    .ok()?;
    helper(HELPER_FLAG, &[], &order)
}

/// Runs this program again for what needs another program's console: a process attached to a console dies with it.
pub fn helper(flag: &str, args: &[&str], input: &str) -> Option<String> {
    let mut command = Command::new(std::env::current_exe().ok()?);
    command.arg(flag).args(args);
    run(command, input, Duration::from_secs(15))
}

/// Body of the helper process.
pub fn helper_main() {
    let mut order = String::new();
    let outcome = match std::io::stdin()
        .read_to_string(&mut order)
        .ok()
        .and_then(|_| serde_json::from_str(&order).ok())
    {
        Some(order) => deliver(&order),
        None => Outcome::Failed,
    };
    println!(
        "{}",
        serde_json::to_value(outcome)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    );
}

fn deliver(order: &Order) -> Outcome {
    let read = || read_local(order.pid).filter(|e| e.session_id == order.sid);
    let Some(before) = read() else { return Outcome::Gone };
    let Some(console) = Console::attach(order.pid) else {
        return Outcome::Failed;
    };
    let look = || {
        let (lines, cursor) = console.screen()?;
        prompt::read(&lines, cursor)
    };
    match look() {
        Some(p) if p.draft => return Outcome::Draft,
        Some(_) if read().is_some_and(|e| can_receive(&e.status)) => {}
        _ => return Outcome::Blocked,
    }
    println!("{WRITING}");
    let _ = std::io::stdout().flush();
    if !console.write(&order.text) {
        return Outcome::Typed;
    }
    let ready = (0..20).any(|_| {
        std::thread::sleep(Duration::from_millis(100));
        look().is_some_and(|p| prompt::holds(&p, &order.text)) && read().is_some_and(|e| can_receive(&e.status))
    });
    if !ready || !console.write("\r") {
        return Outcome::Typed;
    }
    for _ in 0..30 {
        if read().is_some_and(|e| e.prompted_at != before.prompted_at) {
            return Outcome::Sent;
        }
        if before.status == "busy" && look().is_some_and(|p| !p.draft) {
            return Outcome::Queued;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Outcome::Unconfirmed
}

/// `None` when the host cannot be reached.
pub fn list_remote(remote: &Remote) -> Option<Vec<Session>> {
    parse_remote(&remote.name, &remote.target, &ssh(&remote.target, "ACTION=\"list\"\n")?)
}

fn send_remote(target: &str, session: &Session, text: &str) -> Option<String> {
    let bytes = text.bytes().map(|b| format!("{b:02x}")).collect::<String>();
    ssh(target, &format!("ACTION=\"send\"\n{}TEXT_HEX=\"{bytes}\"\n", address(session)?))
}

/// Selects the tmux window of the session, if a terminal displays that tmux, and returns the title it gives it.
pub fn show_remote(target: &str, session: &Session) -> Option<String> {
    let answer = ssh(target, &format!("ACTION=\"show\"\n{}", address(session)?))?;
    Some(answer.trim_end().strip_prefix("shown\t")?.to_owned())
}

fn address(session: &Session) -> Option<String> {
    // The session id comes from the remote host and goes into a script.
    let safe = session.sid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    safe.then(|| format!("PID={}\nSID=\"{}\"\n", session.pid, session.sid))
}

fn ssh(target: &str, vars: &str) -> Option<String> {
    // The full path: a program named ssh.exe next to the app must not receive the messages.
    let path = PathBuf::from(std::env::var_os("SystemRoot")?)
        .join("System32")
        .join("OpenSSH")
        .join("ssh.exe");
    let mut command = Command::new(path);
    // It connects often and by itself: nothing of this PC is lent to the other one, whatever the user's own settings say.
    command.args(["-T", "-a", "-x", "-o", "ClearAllForwardings=yes", "-o", "PermitLocalCommand=no"]);
    command.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=4", "--", target, "python3 -I -"]);
    run(command, &format!("{vars}{REMOTE_SCRIPT}"), Duration::from_secs(20))
}

/// Runs a program without a window and returns what it printed, even if it was cut off.
fn run(mut command: Command, input: &str, timeout: Duration) -> Option<String> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .ok()?;
    let (mut stdin, stdout) = (child.stdin.take()?, child.stdout.take()?);
    let input = input.to_owned();
    std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.take(MAX_ANSWER).read_to_end(&mut out);
        String::from_utf8_lossy(&out).into_owned()
    });
    let started = Instant::now();
    while matches!(child.try_wait(), Ok(None)) {
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    reader.join().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_after_the_writing_is_never_called_a_failure() {
        assert_eq!(outcome("writing\nsent\n"), Outcome::Sent);
        assert_eq!(outcome("draft\n"), Outcome::Draft);
        assert_eq!(outcome("writing\n"), Outcome::Unknown);
        assert_eq!(outcome(""), Outcome::Failed);
        assert_eq!(outcome("Traceback"), Outcome::Failed);
    }
}
