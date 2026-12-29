//! Reads Claude Code's input box from the screen. A registry status alone does not say what the box holds: a draft,
//! the shell mode (`!`) or a question on screen would turn a dictated phrase into something else.

/// What the box contains, spaces removed (Claude wraps long lines), and whether the user left a draft in it.
#[derive(Debug, PartialEq, Eq)]
pub struct Prompt {
    pub text: String,
    pub draft: bool,
}

fn is_rule(line: &str) -> bool {
    line.trim_start().starts_with("──────")
}

pub fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// `None` when the normal box is not on screen. Same rules in `remote.py`.
pub fn read(lines: &[String], cursor: (usize, usize)) -> Option<Prompt> {
    let end = lines.iter().rposition(|l| is_rule(l))?;
    let start = lines[..end].iter().rposition(|l| is_rule(l))? + 1;
    let first = lines[start..end].first()?.strip_prefix('❯')?;
    let text = squeeze(first) + &squeeze(&lines[start + 1..end].concat());
    // A greyed suggestion leaves the cursor at the start; a draft moves it.
    let draft = !text.is_empty() && cursor != (2, start);
    Some(Prompt { text, draft })
}

/// The box holds the phrase and nothing else. Claude folds long pastes into a label.
pub fn holds(prompt: &Prompt, phrase: &str) -> bool {
    let folded = prompt.text.strip_prefix("[Pastedtext#").and_then(|t| t.strip_suffix(']'));
    prompt.text == squeeze(phrase) || (phrase.len() > 200 && folded.is_some_and(|t| t.chars().all(|c| c.is_ascii_digit())))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: &str = "────────────────────";

    fn screen(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|l| l.to_string()).collect()
    }

    #[test]
    fn the_box_is_read_across_wrapped_lines() {
        let s = screen(&["● réponse", RULE, "❯\u{a0}Relance les", "  tests.", RULE, "  état"]);
        let p = read(&s, (8, 3)).unwrap();
        assert!(p.draft && holds(&p, "Relance les tests.") && !holds(&p, "Relance les tests"));
    }

    #[test]
    fn a_draft_is_told_apart_from_a_suggestion() {
        let s = screen(&[RULE, "❯ lance les tests", RULE]);
        assert!(!read(&s, (2, 1)).unwrap().draft);
        assert!(read(&s, (17, 1)).unwrap().draft);
        assert_eq!(
            read(&screen(&[RULE, "❯", RULE]), (2, 1)),
            Some(Prompt {
                text: String::new(),
                draft: false
            })
        );
    }

    #[test]
    fn any_other_screen_is_refused() {
        for lines in [
            &[RULE, "! ls", RULE][..],
            &[RULE, " Do you want to proceed?", " ❯ 1. Yes", "   2. No"],
            &[RULE, " Do you want to proceed?", " ❯ 1. Yes", RULE],
            &["user@host:~$ "],
            &[],
        ] {
            assert_eq!(read(&screen(lines), (2, 1)), None, "{lines:?}");
        }
    }

    #[test]
    fn a_folded_paste_counts_only_alone_and_for_a_long_phrase() {
        let long = "mot ".repeat(100);
        let prompt = |t: &str| Prompt {
            text: squeeze(t),
            draft: true,
        };
        assert!(holds(&prompt("[Pasted text #1]"), &long));
        assert!(!holds(&prompt("[Pasted text #1]"), "court"));
        assert!(!holds(&prompt("brouillon [Pasted text #1]"), &long));
    }
}
