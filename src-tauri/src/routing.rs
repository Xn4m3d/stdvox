//! Which session a phrase is for. The last active session is the target, unless the user names another one.
//! Measured on real messages (2026-12-28): one of the last two active sessions is the right one 97 % of the time,
//! and guessing from the subject does no better.

use crate::say;
use crate::sessions::Session;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Send,
    Cancel,
    Next,
}

pub fn sort_by_activity(sessions: &mut [Session]) {
    sessions.sort_by(|a, b| a.age_ms.cmp(&b.age_ms).then_with(|| a.sid.cmp(&b.sid)));
}

const STOP: &[&str] = &[
    "le", "la", "les", "l", "un", "une", "des", "de", "du", "d", "et", "ou", "a", "au", "aux", "en", "dans", "sur", "pour", "par", "avec", "ma",
    "mon", "mes", "me", "ce", "cette", "ces", "que", "qui", "il", "elle", "est", "session", "claude", "the", "of", "to", "and", "or", "an", "in",
    "on", "for", "with", "my", "this", "that", "is", "it", "about",
];

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .chars()
        .map(fold)
        .collect::<String>()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

fn fold(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        c if c.is_alphanumeric() => c,
        _ => ' ',
    }
}

fn content(words: &[String]) -> Vec<&str> {
    words.iter().map(String::as_str).filter(|w| !STOP.contains(w)).collect()
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = diagonal + usize::from(ca != *cb);
            diagonal = row[j + 1];
            row[j + 1] = cost.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

/// Tolerates one or two wrong letters in long words: names are often misheard.
fn sounds_like(a: &str, b: &str) -> bool {
    let allowed = match a.chars().count().min(b.chars().count()) {
        0..=4 => 0,
        5..=7 => 1,
        _ => 2,
    };
    a == b || distance(a, b) <= allowed
}

/// Unique session whose name best matches the words. Words shared by several names count less.
fn best_match(heard: &[&str], sessions: &[Session]) -> Option<(usize, usize)> {
    let names: Vec<Vec<String>> = sessions
        .iter()
        .map(|s| content(&words(&s.name)).into_iter().map(str::to_owned).collect())
        .collect();
    // "prof martin" must match "profmartin".
    let pairs: Vec<String> = heard.windows(2).map(|p| p.concat()).collect();
    let is_heard = |w: &str| heard.iter().any(|h| sounds_like(h, w)) || pairs.iter().any(|p| sounds_like(p, w));
    let mut scores: Vec<(f64, usize, usize)> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let found: Vec<&String> = name.iter().filter(|w| is_heard(w)).collect();
            let score = found.iter().map(|w| 1.0 / names.iter().filter(|n| n.contains(w)).count() as f64).sum();
            (score, found.len(), i)
        })
        .collect();
    scores.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (score, found, index) = *scores.first()?;
    let unique = scores.get(1).is_none_or(|second| second.0 < score);
    (score > 0.0 && unique).then_some((index, found))
}

/// The session named at the start of the phrase: "pour le blog, …", "dis à test de …".
pub fn named(text: &str, sessions: &[Session]) -> Option<usize> {
    let clause = text.split([',', ':', '.', ';', '!', '?']).next().unwrap_or("");
    let all = words(clause);
    let start = match all.iter().map(String::as_str).take(2).collect::<Vec<_>>()[..] {
        ["dis" | "demande" | "envoie", "a" | "au"] | ["send" | "say" | "talk", "to"] => 2,
        ["pour" | "session" | "a" | "vers" | "for" | "tell" | "ask", ..] => 1,
        _ => return None,
    };
    let short_clause = all.len() - start <= 6 && clause.len() < text.trim_end_matches(['.', '!', '?']).len();
    let zone = content(&all[start..all.len().min(start + if short_clause { 6 } else { 4 })]);
    let (index, found) = best_match(&zone, sessions)?;
    (found * 2 >= zone.len()).then_some(index)
}

/// Another session the phrase seems to talk about. Only shown, never chosen.
pub fn hint(text: &str, sessions: &[Session], selected: usize) -> Option<usize> {
    let all = words(text);
    let heard: Vec<&str> = content(&all).into_iter().filter(|w| w.chars().count() >= 4).collect();
    best_match(&heard, sessions).map(|(i, _)| i).filter(|i| *i != selected)
}

/// What to say to move to the next session, as shown to the user.
pub fn next_word(french: bool) -> &'static str {
    if french { "l'autre" } else { "next" }
}

/// Refuses the words that would act by accident, or that already mean something else.
pub fn check_words(send: &[String], cancel: &[String]) -> Result<(), String> {
    for list in [send, cancel] {
        if list.is_empty() || list.len() > 8 {
            return Err(say!("Between one and eight words, please.", "Il faut entre un et huit mots."));
        }
        for said in list {
            let all = words(said);
            // The models write short words out of a breath or a noise.
            if all.concat().chars().count() < 4 {
                return Err(say!(
                    "“{said}” is too short, a noise could be enough.",
                    "« {said} » est trop court, un bruit pourrait suffire."
                ));
            }
            if all.len() > 4 || said.chars().count() > 40 {
                return Err(say!("“{said}” is too long.", "« {said} » est trop long."));
            }
        }
    }
    let taken = send
        .iter()
        .find(|w| command(w, &[], cancel).is_some())
        .or_else(|| cancel.iter().find(|w| command(w, send, &[]).is_some()));
    taken.map_or(Ok(()), |said| {
        Err(say!("“{said}” already does something else.", "« {said} » sert déjà à autre chose."))
    })
}

/// One wrong letter at most: this sends or forgets a message.
fn is_said(all: &[String], wanted: &str) -> bool {
    let wanted = words(wanted);
    let same = |(a, b): (&String, &String)| a == b || a.chars().count().min(b.chars().count()) >= 6 && distance(a, b) <= 1;
    !wanted.is_empty() && all.len() == wanted.len() && all.iter().zip(&wanted).all(same)
}

/// A spoken command. It must be the whole phrase, so that a sentence can never send anything.
pub fn command(text: &str, send: &[String], cancel: &[String]) -> Option<Command> {
    let all = words(text);
    let rest = match all.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["ok" | "oui" | "allez", _, ..] => &all[1..],
        ["vas", "y", _, ..] => &all[2..],
        _ => &all[..],
    };
    let said = |list: &[String]| list.iter().any(|w| is_said(&all, w) || is_said(rest, w));
    if said(send) {
        return Some(Command::Send);
    }
    if said(cancel) {
        return Some(Command::Cancel);
    }
    let has = |list: &[String], word: &str| list.iter().any(|w| words(w) == [word]);
    let (sends, cancels) = (
        has(send, "envoie") || has(send, "envoyer"),
        has(cancel, "annule") || has(cancel, "annuler"),
    );
    match rest.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["envoie" | "envoi" | "envoies" | "envoyer" | "envoyez" | "envoye"] if sends => Some(Command::Send),
        ["envoie" | "envoies" | "envoyer" | "envoyez", "le" | "ca" | "envoie"] if sends => Some(Command::Send),
        // What the model writes for a lone "envoie". "On voit" is left out: people say it to each other.
        ["en", "voie" | "voies" | "voit" | "vois" | "voix" | "voient"] if sends => Some(Command::Send),
        ["next" | "other" | "another"] | ["next" | "another" | "other", "one"] | ["the", "next" | "other"] | ["the", "next" | "other", "one"] => {
            Some(Command::Next)
        }
        ["annule" | "annuler" | "annulez" | "annules"] if cancels => Some(Command::Cancel),
        ["autre" | "suivant" | "suivante"] | ["l" | "un" | "une" | "la" | "le", "autre" | "suivant" | "suivante"] => Some(Command::Next),
        _ => None,
    }
}

/// Whether a word is only the sound of someone looking for the next one, however long it lasts. In other languages some of
/// these are real words ("um" in German and Portuguese, "heu" in Catalan).
fn hesitation(word: &str, language: &str) -> bool {
    let mut sound: Vec<char> = word.to_lowercase().chars().collect();
    sound.dedup();
    match sound.iter().collect::<String>().as_str() {
        "euh" | "uh" | "uhm" => true,
        "heu" => language == "fr",
        "um" | "erm" => language == "en",
        _ => false,
    }
}

/// The text without its "euh" and "um", nor the commas that came with them.
pub fn without_hesitations(text: &str, language: &str) -> String {
    const ENDS: [char; 3] = ['.', '?', '!'];
    let mut kept: Vec<String> = Vec::new();
    let (mut dropped, mut capital) = (false, false);
    for word in text.split_whitespace() {
        let sound = word.trim_end_matches([',', ';', ':', '.', '…', '?', '!']);
        let quoted = kept.last().is_some_and(|w| w.ends_with('«'));
        if !quoted && hesitation(sound, language) {
            dropped = true;
            capital |= sound.starts_with(char::is_uppercase);
            // It closed the sentence: the word before does it instead. An ellipsis only draws the sound out.
            let end = &word[sound.len()..];
            if end.len() == 1
                && end.ends_with(ENDS)
                && let Some(last) = kept.last_mut()
                && !last.ends_with(ENDS)
            {
                last.truncate(last.trim_end_matches(',').len());
                last.push_str(end);
            }
            continue;
        }
        let mut letters = word.chars();
        kept.push(match letters.next() {
            Some(first) if capital => first.to_uppercase().chain(letters).collect(),
            _ => word.to_owned(),
        });
        capital = false;
    }
    if !dropped {
        return text.to_owned();
    }
    kept.join(" ").trim_end_matches(',').to_owned()
}

/// One line that can only be read as a message: no control character, and it starts like a sentence, since
/// Claude Code reads some first characters as a command (`/`), a shell line (`!`), a note (`#`) or a background task (`&`).
pub fn clean(text: &str) -> String {
    let line = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    line.trim_start_matches(|c: char| !c.is_alphanumeric() && !"«\"'(".contains(c))
        .trim_end_matches(['\\', ' '])
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sessions(names: &[&str]) -> Vec<Session> {
        let make = |(i, n): (usize, &&str)| Session {
            host: String::new(),
            target: None,
            pid: i as u32,
            sid: i.to_string(),
            name: n.to_string(),
            status: "idle".into(),
            title: String::new(),
            shown: false,
            age_ms: i as u64,
        };
        names.iter().enumerate().map(make).collect()
    }

    fn sample() -> Vec<Session> {
        sessions(&[
            "Refonte du blog",
            "test",
            "Notes de profmartin",
            "Couplage du capteur avec ma station",
            "Blog des voyages",
        ])
    }

    #[test]
    fn a_named_session_wins() {
        let s = sample();
        assert_eq!(named("Dis à test de me donner l'heure.", &s), Some(1));
        assert_eq!(named("Pour prof martin, raccourcis le texte.", &s), Some(2));
        assert_eq!(named("Pour la station, relance le service.", &s), Some(3));
        assert_eq!(named("Pour la refonte du blog : change le titre.", &s), Some(0));
        assert_eq!(named("Pour les voyagés, change le titre.", &s), Some(4), "one misheard letter");
        assert_eq!(named("Pour les visages, change le titre.", &s), None, "another word");
    }

    #[test]
    fn an_ordinary_phrase_names_nothing() {
        let s = sample();
        assert_eq!(named("Relance le test et dis-moi ce qui échoue.", &s), None);
        assert_eq!(named("Pour demain il faut que tout soit prêt.", &s), None);
        assert_eq!(named("Pour le blog, change le titre.", &s), None, "two sessions share the word");
        assert_eq!(named("", &s), None);
        assert_eq!(named("pour", &s), None);
    }

    #[test]
    fn the_hint_is_never_the_selected_session() {
        let s = sample();
        assert_eq!(hint("la station ne répond plus", &s, 0), Some(3));
        assert_eq!(hint("la station ne répond plus", &s, 3), None);
        assert_eq!(hint("corrige la faute", &s, 0), None);
    }

    #[test]
    fn a_command_must_be_the_whole_phrase() {
        assert_eq!(command("Envoie.", &["envoie".into()], &["annule".into()]), Some(Command::Send));
        assert_eq!(command(" Envoyé !", &["envoie".into()], &["annule".into()]), Some(Command::Send));
        assert_eq!(command("L'autre.", &["envoie".into()], &["annule".into()]), Some(Command::Next));
        assert_eq!(command("Annule", &["envoie".into()], &["annule".into()]), Some(Command::Cancel));
        for phrase in ["En voit.", "En voie", "Ok, envoie.", "Vas-y, envoie-le !", "Envoie ça."] {
            assert_eq!(command(phrase, &["envoie".into()], &["annule".into()]), Some(Command::Send), "{phrase}");
        }
        for phrase in [
            "On voit.",
            "Ok, on voit.",
            "Ok",
            "Vas-y",
            "En voiture",
            "Envoie-moi le fichier",
            "n'envoie pas",
            "j'annule tout",
            "un autre jour",
            "",
        ] {
            assert_eq!(command(phrase, &["envoie".into()], &["annule".into()]), None, "{phrase}");
        }
    }

    #[test]
    fn the_last_active_session_comes_first() {
        let mut s = sessions(&["a", "b", "c"]);
        s[0].age_ms = 900;
        sort_by_activity(&mut s);
        assert_eq!(s.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["b", "c", "a"]);
    }

    #[test]
    fn the_message_cannot_act_as_a_command_or_a_key() {
        assert_eq!(clean("  bonjour\r\nà \x1b[A tous\t€ "), "bonjour à [A tous €");
        assert_eq!(clean("/clear"), "clear");
        assert_eq!(clean("! rm -rf x"), "rm -rf x");
        assert_eq!(clean("& # lance"), "lance");
        assert_eq!(clean("« Oui » dit-il"), "« Oui » dit-il");
        assert_eq!(clean("fin \\"), "fin");
    }

    #[test]
    fn hesitations_go_away_and_words_stay() {
        let fr = |text: &str| without_hesitations(text, "fr");
        assert_eq!(
            fr("un texte de dictée avec euh Alt euh crochet deux fois."),
            "un texte de dictée avec Alt crochet deux fois."
        );
        assert_eq!(fr("Euh, je pense que, euh, oui."), "Je pense que, oui.");
        assert_eq!(fr("C'est fini, euh. Euuuh... on y va, heu"), "C'est fini. On y va");
        assert_eq!(fr("Tu viens euh ?"), "Tu viens ?");
        for untouched in ["Il a eu peur, eux aussi, heureux.", "deux  espaces", "Uh-huh, le mot « euh »"] {
            assert_eq!(fr(untouched), untouched);
        }
        assert_eq!(without_hesitations("Um, I think, uh, we should erm go", "en"), "I think, we should go");
        assert_eq!(without_hesitations("Es geht um neun, uh, los", "de"), "Es geht um neun, los");
        assert_eq!(without_hesitations("Heu vist um gat", "ca"), "Heu vist um gat");
        // Nothing left to read as a command, and nothing at all when there was nothing else.
        assert_eq!(clean(&fr("euh /clear")), "clear");
        assert_eq!(clean(&fr("Euh... euh.")), "");
    }

    #[test]
    fn the_user_chooses_the_words_that_send() {
        let list = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mine = list(&["envoie", "exécution", "c'est parti"]);
        let stop = list(&["annule", "cancel", "stop"]);
        for phrase in ["Stop !", "Cancel.", "Annuler", "Annulez."] {
            assert_eq!(command(phrase, &mine, &stop), Some(Command::Cancel), "{phrase}");
        }
        assert_eq!(command("Stoppe le serveur.", &mine, &stop), None);
        assert!(check_words(&mine, &list(&["envoyer"])).is_err() && check_words(&mine, &[]).is_err());
        for phrase in ["Exécution !", "Ok, exécution.", "Exécutions", "C'est parti.", "Envoie.", "En voie."] {
            assert_eq!(command(phrase, &mine, &stop), Some(Command::Send), "{phrase}");
        }
        for phrase in ["Lance l'exécution.", "Exécution du script", "Élection", "Parti."] {
            assert_eq!(command(phrase, &mine, &stop), None, "{phrase}");
        }
        assert_eq!(command("En voie.", &list(&["exécution"]), &stop), None);
        assert!(check_words(&mine, &stop).is_ok());
        for bad in [&[][..], &["go"], &["annule"], &["l'autre"], &["  "], &["un deux trois quatre cinq"]] {
            assert!(check_words(&list(bad), &stop).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn english_works_the_same() {
        let s = sessions(&["Blog redesign", "test", "Kitchen sensor", "Login fix"]);
        assert_eq!(named("Tell the blog to change its title.", &s), Some(0));
        assert_eq!(named("For the login, run the tests again.", &s), Some(3));
        assert_eq!(named("Ask the kitchen sensor for its last value.", &s), Some(2));
        assert_eq!(named("Tell me what fails.", &s), None);
        assert_eq!(named("For tomorrow everything must be ready.", &s), None);
        let (send, cancel) = crate::config::words(false);
        assert!(check_words(&send, &cancel).is_ok());
        for (phrase, wanted) in [
            ("Send.", Some(Command::Send)),
            // People say it to each other: never enough to send.
            ("Sent.", None),
            ("Ok, send it!", Some(Command::Send)),
            ("Cancel.", Some(Command::Cancel)),
            ("Stop.", Some(Command::Cancel)),
            ("The next one.", Some(Command::Next)),
            ("Send me the file.", None),
            ("Next time.", None),
        ] {
            assert_eq!(command(phrase, &send, &cancel), wanted, "{phrase}");
        }
    }
}
