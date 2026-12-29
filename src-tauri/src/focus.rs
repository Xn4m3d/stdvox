//! Brings the terminal of a session to the front: its window, its tab and, on a remote host, its tmux window.

use crate::delivery::{self, helper};
use crate::lang::pick;
use crate::sessions::Session;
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
pub fn show(session: &Session) -> Result<(), &'static str> {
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
