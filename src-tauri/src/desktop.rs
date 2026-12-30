//! The Claude desktop app. It takes a text through a link and leaves it in its input box, where the user sends it:
//! https://support.claude.com/en/articles/14729294-open-claude-desktop-with-a-link

use crate::config::Desktop;
use crate::delivery::Outcome;
use crate::lang::pick;
use crate::sessions::Session;
use crate::win;

/// Stands for the id of a session, which is never that short.
const SID: &str = "desktop";
/// The link goes through several parts of Windows and of the app. A longer text travels by the clipboard.
const LONGEST_LINK: usize = 2000;

/// Its place in the list of sessions.
pub fn row() -> Session {
    Session {
        host: String::new(),
        target: None,
        pid: 0,
        sid: SID.into(),
        name: pick("Claude app", "Appli Claude").into(),
        status: "app".into(),
        age_ms: u64::MAX,
        title: String::new(),
        shown: false,
    }
}

pub fn is_app(session: &Session) -> bool {
    // A remote computer chooses the rest of what it says about its sessions, not this.
    session.target.is_none() && session.sid == SID
}

pub fn installed() -> bool {
    win::opens_links("claude")
}

/// The one the user is looking at: not Claude Code, whose window belongs to its terminal.
pub fn in_front(window: isize) -> bool {
    win::class_of(window) == "Chrome_WidgetWin_1"
        && win::process_name(win::process_of(window)).is_some_and(|name| name.eq_ignore_ascii_case("claude.exe"))
}

fn link(kind: Desktop, text: &str) -> String {
    let place = if kind == Desktop::Code { "code" } else { "claude.ai" };
    let mut link = format!("claude://{place}/new");
    if !text.is_empty() {
        link += "?q=";
        for byte in text.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                link.push(char::from(byte));
            } else {
                link += &format!("%{byte:02X}");
            }
        }
    }
    link
}

/// Too long for a link: the caller copies it, and the user pastes it.
pub fn too_long(kind: Desktop, text: &str) -> bool {
    link(kind, text).len() > LONGEST_LINK
}

/// Opens a new conversation that holds the text. Nothing is sent.
pub fn open(kind: Desktop, text: &str) -> Outcome {
    let long = too_long(kind, text);
    let link = link(kind, if long { "" } else { text });
    match (win::open_link(&link), long) {
        (false, _) => Outcome::Failed,
        (true, true) => Outcome::Pasted,
        (true, false) => Outcome::Opened,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_cannot_add_anything_to_the_link() {
        assert_eq!(
            link(Desktop::Chat, "Où ? a&folder=C:\\x #1\n"),
            "claude://claude.ai/new?q=O%C3%B9%20%3F%20a%26folder%3DC%3A%5Cx%20%231%0A"
        );
        assert_eq!(link(Desktop::Code, ""), "claude://code/new");
        assert!(too_long(Desktop::Chat, &"é".repeat(400)) && !too_long(Desktop::Chat, &"e".repeat(1900)));
        assert!(is_app(&row()));
        let far = Session {
            target: Some("me@laptop".into()),
            ..row()
        };
        assert!(!is_app(&far), "another computer cannot take its place");
    }

    /// `SAYWHERE_TEXT="…" cargo test -- --ignored --exact desktop::tests::opens_the_real_app`
    #[test]
    #[ignore = "opens the Claude app"]
    fn opens_the_real_app() {
        let text = std::env::var("SAYWHERE_TEXT").unwrap_or_default();
        assert!(installed());
        println!("{:?}", open(Desktop::Chat, &text));
    }
}
