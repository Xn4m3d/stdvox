//! Brings the terminal of a session to the front: its window, its tab and, on a remote host, its tmux window.

use crate::config::{Desktop, Remote};
use crate::delivery::{self, Outcome, helper};
use crate::lang::pick;
use crate::sessions::{Session, can_be_typed_in, list_local, read_local};
use crate::win;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationSelectionItemPattern, TreeScope_Descendants, UIA_ControlTypePropertyId,
    UIA_SelectionItemPatternId, UIA_TabItemControlTypeId,
};

pub const HELPER_FLAG: &str = "--terminal-of";

/// Body of the helper process: prints the window and the title of the terminal a process runs in.
pub fn helper_main(pid: Option<&String>) {
    if let Some((window, title)) = pid.and_then(|p| p.parse().ok()).and_then(win::terminal_of) {
        println!("{window}\t{title}");
    }
}

fn nowhere() -> &'static str {
    pick(
        "No terminal on this PC shows this session.",
        "Cette session n'est affichée dans aucun terminal de ce PC.",
    )
}

/// Returns what to tell the user when it did not work.
pub fn show(session: &Session, desktop: Desktop) -> Result<(), &'static str> {
    if crate::desktop::is_app(session) {
        return if crate::desktop::open(desktop, "") == Outcome::Failed {
            Err(pick("The Claude app did not open.", "L'appli Claude ne s'est pas ouverte."))
        } else {
            Ok(())
        };
    }
    let (window, title) = match &session.target {
        None => terminal(session.pid).ok_or_else(nowhere)?,
        Some(target) => remote_terminal(target, session)?,
    };
    if let Err(e) = select_tab(window, &title) {
        eprintln!("tab: {e}");
    }
    if win::bring_to_front(window) {
        Ok(())
    } else {
        Err(pick(
            "Windows refused to bring this terminal to the front.",
            "Windows a refusé de mettre ce terminal devant.",
        ))
    }
}

/// The local session whose terminal is the active tab of this window.
pub fn local_in(window: isize, title: &str, sessions: &[Session]) -> Option<String> {
    let here = |s: &Session| terminal(s.pid).is_some_and(|(w, t)| w == window && same_title(&t, title));
    std::thread::scope(|scope| {
        let checks: Vec<_> = sessions
            .iter()
            .filter(|s| s.target.is_none())
            .map(|s| (s, scope.spawn(move || here(s))))
            .collect();
        checks
            .into_iter()
            .filter_map(|(s, check)| check.join().ok()?.then(|| s.sid.clone()))
            .next()
    })
}

/// Why nothing was typed in a terminal.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Permission,
    /// The computer the terminal is connected to did not say what its sessions are doing.
    NoAnswer(String),
}

/// A terminal that can be typed in, as long as `holds` says so.
pub struct Checked {
    window: isize,
    title: String,
    locals: Vec<u32>,
}

impl Checked {
    pub fn holds(&self) -> bool {
        same_title(&win::title(self.window), &self.title)
            && self
                .locals
                .iter()
                .all(|pid| read_local(*pid).is_some_and(|e| can_be_typed_in(&e.state())))
    }
}

/// Looks at what this terminal shows right now: a dictated digit must never approve a permission. Another session that
/// waits for one elsewhere does not matter.
/// Editors and other terminals do not say which session they show: all those that run inside count, and `None` means
/// that there is none.
pub fn check(window: isize, terminal_window: bool, remotes: &[Remote]) -> Result<Option<Checked>, Refusal> {
    enum Who<'a> {
        Local(&'a Session),
        Remote(&'a Remote),
        /// Connected to something else, or to one of the remotes under another name.
        Elsewhere,
    }
    let title = win::title(window);
    let locals = list_local();
    let known = |pid| {
        let line = win::command_line(pid)?;
        remotes.iter().find(|r| is_terminal_to(&line, &r.target))
    };
    let connected = ["ssh.exe", "wsl.exe"]
        .into_iter()
        .flat_map(win::processes)
        .map(|pid| (pid, known(pid).map_or(Who::Elsewhere, Who::Remote)));
    let mut all: Vec<_> = locals.iter().map(|s| (s.pid, Who::Local(s))).chain(connected).collect();
    if !terminal_window {
        let parents = win::parents();
        let owner = win::process_of(window);
        // The connections an editor opens for itself say nothing of what is typed in it.
        let other_terminal = win::is_other_terminal(window);
        all.retain(|(pid, who)| {
            !matches!(who, Who::Elsewhere)
                && win::runs_inside(*pid, owner, &parents)
                    // It may be here, unless it is seen in another window.
                    .unwrap_or_else(|| other_terminal && terminal(*pid).is_none())
        });
        if all.is_empty() {
            return Ok(None);
        }
    }
    let places = if terminal_window {
        std::thread::scope(|scope| {
            let looks: Vec<_> = all.iter().map(|(pid, _)| scope.spawn(|| terminal(*pid))).collect();
            looks.into_iter().map(|l| l.join().ok().flatten()).collect::<Vec<_>>()
        })
    } else {
        vec![Some((window, String::new())); all.len()]
    };
    let mut checked = Checked {
        window,
        title,
        locals: Vec::new(),
    };
    for i in possible(&places, window, &checked.title) {
        let states = match &all[i].1 {
            Who::Local(s) => {
                checked.locals.push(s.pid);
                vec![s.status.clone()]
            }
            Who::Remote(r) => {
                let list = delivery::list_remote(r).ok_or_else(|| Refusal::NoAnswer(r.name.clone()))?;
                shown_by(&checked.title, list)
            }
            // One that is off says nothing about a terminal that may well be connected to another computer.
            Who::Elsewhere => shown_by(&checked.title, remotes.iter().filter_map(delivery::list_remote).flatten().collect()),
        };
        if !states.iter().all(|s| can_be_typed_in(s)) {
            return Err(Refusal::Permission);
        }
    }
    Ok(Some(checked))
}

/// The state of the session with this title or, without any, of all of them.
fn shown_by(title: &str, list: Vec<Session>) -> Vec<String> {
    match remote_titled(title, &list) {
        Some(s) => vec![s.status.clone()],
        None => list.into_iter().map(|s| s.status).collect(),
    }
}

/// Which of these can be the one on screen: those with this very title or, without any, all that could be in this window.
fn possible(places: &[Option<(isize, String)>], window: isize, title: &str) -> Vec<usize> {
    let all = || places.iter().enumerate();
    let exact: Vec<usize> = all()
        .filter(|(_, p)| p.as_ref().is_some_and(|(w, t)| *w == window && same_title(t, title)))
        .map(|(i, _)| i)
        .collect();
    if exact.is_empty() {
        all()
            .filter(|(_, p)| p.as_ref().is_none_or(|(w, _)| *w == window))
            .map(|(i, _)| i)
            .collect()
    } else {
        exact
    }
}

/// The remote session shown by a terminal with this title.
pub fn remote_titled<'a>(title: &str, sessions: &'a [Session]) -> Option<&'a Session> {
    let found: Vec<&Session> = sessions.iter().filter(|s| s.target.is_some() && same_title(&s.title, title)).collect();
    let mut shown = found.iter().filter(|s| s.shown);
    match (found.len(), shown.next(), shown.next()) {
        (1, ..) => Some(found[0]),
        (_, Some(one), None) => Some(one),
        _ => None,
    }
}

fn terminal(pid: u32) -> Option<(isize, String)> {
    let answer = helper(HELPER_FLAG, &[&pid.to_string()], "")?;
    let (window, title) = answer.trim_end().split_once('\t')?;
    Some((window.parse().ok()?, title.to_owned()))
}

fn remote_terminal(target: &str, session: &Session) -> Result<(isize, String), &'static str> {
    let connected = || {
        win::processes("ssh.exe")
            .into_iter()
            .filter(|pid| win::command_line(*pid).is_some_and(|c| is_terminal_to(&c, target)))
    };
    if connected().next().is_none() {
        return Err(nowhere());
    }
    let wanted = delivery::show_remote(target, session).ok_or_else(nowhere)?;
    // The title takes a moment to come back from the host.
    for _ in 0..4 {
        std::thread::sleep(std::time::Duration::from_millis(120));
        if let Some(found) = connected().filter_map(terminal).find(|(_, title)| same_title(title, &wanted)) {
            return Ok(found);
        }
    }
    let mut left = connected().filter_map(terminal);
    match (left.next(), left.next()) {
        (Some(only), None) => Ok(only),
        (None, _) => Err(nowhere()),
        _ => Err(pick(
            "Several terminals are connected to this computer, I cannot tell which one to show.",
            "Plusieurs terminaux sont reliés à cette machine, je ne sais pas lequel montrer.",
        )),
    }
}

/// An interactive connection to the host: no tunnel, and no command after the address unless a terminal is asked for.
fn is_terminal_to(command_line: &str, target: &str) -> bool {
    let words: Vec<&str> = command_line.split_whitespace().map(|word| word.trim_matches('"')).collect();
    let Some(at) = words.iter().position(|word| *word == target) else {
        return false;
    };
    let options = &words[..at];
    let has = |flags: &[&str]| options.iter().any(|o| flags.contains(o));
    !has(&["-N", "-T", "-W", "-f"]) && (at + 1 == words.len() || has(&["-t", "-tt"]))
}

/// Claude animates the first character of its title.
fn same_title(a: &str, b: &str) -> bool {
    let bare = |t: &str| t.trim_start_matches(|c: char| !c.is_alphanumeric()).trim_end().to_owned();
    (a == b && !a.is_empty()) || (!bare(a).is_empty() && bare(a) == bare(b))
}

fn select_tab(window: isize, title: &str) -> windows::core::Result<()> {
    // SAFETY: COM calls on objects owned here; a stale window makes them return an error.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let is_tab = automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_TabItemControlTypeId.0))?;
        let tabs = automation
            .ElementFromHandle(HWND(window as *mut _))?
            .FindAll(TreeScope_Descendants, &is_tab)?;
        let tabs = (0..tabs.Length()?)
            .map(|i| tabs.GetElement(i))
            .collect::<windows::core::Result<Vec<IUIAutomationElement>>>()?;
        for tab in tabs {
            if same_title(&tab.CurrentName()?.to_string(), title) {
                return tab
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)?
                    .Select();
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_match_whatever_the_animation() {
        assert!(same_title("◐ Fix the login", "✳ Fix the login") && same_title("laptop:Blog", "laptop:Blog"));
        assert!(!same_title("◐ Fix the login", "✳ Other") && !same_title("◐", "✳"));
    }

    #[test]
    fn every_session_that_may_be_on_screen_counts_and_no_other() {
        let at = |window, title: &str| Some((window, title.to_owned()));
        let places = [at(1, "✳ Blog"), at(1, "◐ Claude Code"), at(1, "✳ Claude Code"), at(2, "✳ Blog"), None];
        assert_eq!(possible(&places, 1, "◐ Blog"), [0]);
        assert_eq!(possible(&places, 1, "✳ Claude Code"), [1, 2], "two tabs with the same title");
        assert_eq!(possible(&places, 1, "PowerShell"), [0, 1, 2, 4], "a renamed tab hides any of them");
        assert_eq!(possible(&places, 3, "PowerShell"), [4]);
    }

    #[test]
    fn a_shared_title_is_settled_by_what_tmux_shows_now() {
        let make = |sid: &str, title: &str, shown| Session {
            host: "L".into(),
            target: Some("u@h".into()),
            pid: 1,
            sid: sid.into(),
            name: String::new(),
            status: "idle".into(),
            age_ms: 0,
            title: title.into(),
            shown,
        };
        let all = [
            make("a", "L:one", false),
            make("b", "L:claude", false),
            make("c", "L:claude", true),
            make("d", "", true),
        ];
        let found = |title| remote_titled(title, &all).map(|s| s.sid.as_str());
        assert_eq!(
            (found("L:one"), found("L:claude"), found("L:other"), found("")),
            (Some("a"), Some("c"), None, None)
        );
        assert_eq!(
            remote_titled("L:claude", &[make("b", "L:claude", false), make("c", "L:claude", false)]),
            None
        );
    }

    #[test]
    fn only_an_interactive_connection_counts() {
        assert!(is_terminal_to(r#""C:\WINDOWS\System32\OpenSSH\ssh.exe" me@host"#, "me@host"));
        assert!(!is_terminal_to(r#"ssh.exe -T -- me@host "python3 -I -""#, "me@host"));
        assert!(!is_terminal_to("ssh.exe me@host2", "me@host"));
        assert!(is_terminal_to("ssh.exe -t me@host tmux attach", "me@host"));
        assert!(!is_terminal_to("ssh.exe me@host journalctl -f", "me@host") && !is_terminal_to("ssh.exe -N -L 1:h:1 me@host", "me@host"));
    }
}
