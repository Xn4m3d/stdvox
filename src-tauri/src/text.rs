//! From what the model heard to what the user meant to write: hesitations, spoken punctuation and the user's own words.

use crate::config::{Config, Replacement};
use crate::routing;

const ENDS: [char; 4] = ['.', '?', '!', '…'];
const MARKS: [char; 7] = [',', ';', ':', '.', '…', '?', '!'];

/// What the user meant, on several lines when they asked for it.
pub fn polish(heard: &str, config: &Config) -> String {
    let mut text = heard.to_owned();
    if config.drop_hesitations {
        text = without_stutters(&without_hesitations(&text, &config.language), &config.language);
    }
    if config.spoken_punctuation {
        text = punctuate(&text, &config.language);
    }
    text = replace(&text, &config.replacements);
    // Cleaned last: what comes first must still not be read as a command.
    let lines: Vec<String> = text.split('\n').map(routing::clean).collect();
    lines.join("\n").trim_matches('\n').to_owned()
}

/// Where a line break would send the message, such as in a terminal.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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
fn without_hesitations(text: &str, language: &str) -> String {
    let mut kept: Vec<String> = Vec::new();
    let mut capital = false;
    for word in text.split_whitespace() {
        let sound = word.trim_end_matches(MARKS);
        let quoted = kept.last().is_some_and(|w| w.ends_with('«'));
        if quoted || !hesitation(sound, language) {
            kept.push(if capital { capitalised(word) } else { word.to_owned() });
            capital = false;
            continue;
        }
        capital |= sound.starts_with(char::is_uppercase);
        // It closed the sentence: the word before does it instead. An ellipsis only draws the sound out.
        let end = &word[sound.len()..];
        if matches!(end, "." | "?" | "!")
            && let Some(last) = kept.last_mut()
            && !last.ends_with(ENDS)
        {
            last.truncate(last.trim_end_matches(',').len());
            last.push_str(end);
        }
    }
    kept.join(" ").trim_end_matches(',').to_owned()
}

/// Small words said twice while thinking. The others are often meant: "très très", "nous nous", "had had".
fn without_stutters(text: &str, language: &str) -> String {
    let small: &[&str] = match language {
        "fr" => &[
            "je", "tu", "il", "le", "les", "de", "des", "du", "un", "une", "et", "que", "qui", "dans", "pour", "avec", "sur", "mais", "ce", "on", "à",
        ],
        "en" => &["i", "the", "a", "an", "to", "and", "of", "in", "we", "it", "for", "with", "but", "my"],
        _ => &[],
    };
    let mut kept: Vec<&str> = Vec::new();
    for word in text.split_whitespace() {
        let again = kept.last().is_some_and(|last| {
            let last = last.trim_end_matches([',', '…', '.']).to_lowercase();
            small.contains(&last.as_str()) && word.trim_end_matches(',').to_lowercase() == last
        });
        if !again {
            kept.push(word);
        } else if let Some(last) = kept.last_mut() {
            *last = last.trim_end_matches([',', '…', '.']);
        }
    }
    kept.join(" ")
}

fn capitalised(word: &str) -> String {
    let mut letters = word.chars();
    letters
        .next()
        .map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    /// Follows the word before.
    After(&'static str),
    Open(&'static str),
    Close(&'static str),
    Break(&'static str),
    /// "Point" and "period": also common words, only a mark where a sentence ends.
    Stop,
}

/// Longest first: "point virgule" before "virgule".
const FRENCH: &[(&str, Mark)] = &[
    ("point d'interrogation", Mark::After("?")),
    ("points d'interrogation", Mark::After("?")),
    ("point d'exclamation", Mark::After("!")),
    ("points d'exclamation", Mark::After("!")),
    ("points de suspension", Mark::After("…")),
    ("ouvrez les guillemets", Mark::Open("« ")),
    ("ouvre les guillemets", Mark::Open("« ")),
    ("ouvrir les guillemets", Mark::Open("« ")),
    ("fermez les guillemets", Mark::Close(" »")),
    ("ferme les guillemets", Mark::Close(" »")),
    ("fermer les guillemets", Mark::Close(" »")),
    ("ouvrez la parenthèse", Mark::Open("(")),
    ("ouvre la parenthèse", Mark::Open("(")),
    ("ouvrir la parenthèse", Mark::Open("(")),
    ("fermez la parenthèse", Mark::Close(")")),
    ("ferme la parenthèse", Mark::Close(")")),
    ("fermer la parenthèse", Mark::Close(")")),
    ("à la ligne", Mark::Break("\n")),
    ("guillemet ouvrant", Mark::Open("« ")),
    ("guillemets ouvrants", Mark::Open("« ")),
    ("guillemet fermant", Mark::Close(" »")),
    ("guillemets fermants", Mark::Close(" »")),
    ("parenthèse ouvrante", Mark::Open("(")),
    ("parenthèse fermante", Mark::Close(")")),
    ("nouveau paragraphe", Mark::Break("\n\n")),
    ("nouvelle ligne", Mark::Break("\n")),
    ("point virgule", Mark::After(";")),
    ("points virgule", Mark::After(";")),
    ("point-virgule", Mark::After(";")),
    ("deux-points", Mark::After(":")),
    ("virgule", Mark::After(",")),
    ("point", Mark::Stop),
];
const ENGLISH: &[(&str, Mark)] = &[
    ("question mark", Mark::After("?")),
    ("exclamation mark", Mark::After("!")),
    ("exclamation point", Mark::After("!")),
    ("open parenthesis", Mark::Open("(")),
    ("open parentheses", Mark::Open("(")),
    ("close parenthesis", Mark::Close(")")),
    ("close parentheses", Mark::Close(")")),
    ("open quote", Mark::Open("“")),
    ("open quotes", Mark::Open("“")),
    ("close quote", Mark::Close("”")),
    ("close quotes", Mark::Close("”")),
    ("new paragraph", Mark::Break("\n\n")),
    ("new line", Mark::Break("\n")),
    ("newline", Mark::Break("\n")),
    ("full stop", Mark::Stop),
    ("semicolon", Mark::After(";")),
    ("comma", Mark::After(",")),
    ("period", Mark::Stop),
];

/// After one of these the user talks about the mark, or about something else: "la virgule", "un nouveau paragraphe",
/// "au point", "retour à la ligne".
const SPOKEN_OF: &[&str] = &[
    "un",
    "une",
    "le",
    "la",
    "les",
    "l",
    "ce",
    "cet",
    "cette",
    "ces",
    "mon",
    "ma",
    "mes",
    "ton",
    "ta",
    "tes",
    "son",
    "sa",
    "ses",
    "notre",
    "votre",
    "leur",
    "du",
    "des",
    "de",
    "d",
    "au",
    "aux",
    "chaque",
    "quel",
    "quelle",
    "aucun",
    "aucune",
    "sans",
    "par",
    "mot",
    "bon",
    "mauvais",
    "dernier",
    "dernière",
    "premier",
    "première",
    "autre",
    "même",
    "seul",
    "seule",
    "gros",
    "petit",
    "petite",
    "deuxième",
    "second",
    "aller",
    "va",
    "vas",
    "allez",
    "retour",
    "retours",
    "revenir",
    "reviens",
    "revient",
    "passer",
    "passe",
    "passez",
    "passons",
    "pêche",
    "pêcher",
    "a",
    "an",
    "the",
    "this",
    "that",
    "these",
    "each",
    "every",
    "any",
    "no",
    "my",
    "your",
    "his",
    "her",
    "its",
    "our",
    "their",
    "of",
    "word",
    "last",
    "first",
    "next",
    "same",
    "another",
    "one",
    "trial",
    "time",
    "grace",
    "long",
    "short",
];

/// Lower case, without the marks around, with one kind of apostrophe.
fn bare(word: &str) -> String {
    word.trim_end_matches(MARKS).to_lowercase().replace('’', "'")
}

fn punctuate(text: &str, language: &str) -> String {
    let marks: Vec<(Vec<&str>, Mark)> = match language {
        "fr" => FRENCH.to_vec(),
        "en" => ENGLISH.to_vec(),
        // Found by the model: the phrases of one language mean nothing in the other.
        "auto" | "" => [FRENCH, ENGLISH].concat(),
        _ => return text.to_owned(),
    }
    .into_iter()
    .map(|(phrase, mark)| (phrase.split(' ').collect(), mark))
    .collect();
    let words: Vec<&str> = text.split_whitespace().collect();
    let sounds: Vec<String> = words.iter().map(|w| bare(w)).collect();
    // French sets these apart from the word before.
    let french = |mark: &str| language == "fr" && matches!(mark, "?" | "!" | ";" | ":");
    let mut out = String::new();
    let (mut glued, mut capital, mut i) = (true, false, 0);
    while i < words.len() {
        let found = marks
            .iter()
            .find(|(phrase, mark)| sounds[i..].starts_with_words(phrase) && meant(*mark, &words, &sounds, i, phrase.len()));
        let Some((phrase, mark)) = found else {
            if !glued {
                out.push(' ');
            }
            out.push_str(&if capital { capitalised(words[i]) } else { words[i].to_owned() });
            (glued, capital) = (false, capital && !words[i].contains(char::is_alphanumeric));
            i += 1;
            continue;
        };
        i += phrase.len();
        let said_with = &words[i - 1][words[i - 1].trim_end_matches(MARKS).len()..];
        // The model may have written the same mark by itself, apart from the words.
        if !matches!(mark, Mark::Open(_)) {
            i += words[i..].iter().take_while(|w| w.chars().all(|c| MARKS.contains(&c))).count();
        }
        match *mark {
            Mark::Open(open) => {
                if !glued {
                    out.push(' ');
                }
                out.push_str(open);
                glued = true;
            }
            Mark::Close(close) => {
                // The model often puts a comma where the voice paused.
                out.truncate(out.trim_end_matches([' ', ',']).len());
                out.push_str(close);
                if said_with.ends_with(ENDS) {
                    out.push_str(said_with);
                }
                glued = false;
            }
            Mark::Break(lines) => {
                out.truncate(out.trim_end_matches([' ', ',']).len());
                out.push_str(lines);
                (glued, capital) = (true, true);
            }
            Mark::After(_) | Mark::Stop => {
                let sign = if let Mark::After(sign) = *mark { sign } else { "." };
                out.truncate(out.trim_end_matches(|c| c == ' ' || MARKS.contains(&c)).len());
                if french(sign) && !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(sign);
                (glued, capital) = (false, sign.ends_with(ENDS));
            }
        }
    }
    out
}

trait StartsWithWords {
    fn starts_with_words(&self, phrase: &[&str]) -> bool;
}

impl StartsWithWords for [String] {
    fn starts_with_words(&self, phrase: &[&str]) -> bool {
        self.len() >= phrase.len() && self.iter().zip(phrase).all(|(a, b)| a == b)
    }
}

/// Whether the user says the mark rather than speaking of it.
fn meant(mark: Mark, words: &[&str], sounds: &[String], at: usize, len: usize) -> bool {
    let next = words.get(at + len);
    if at == 0 {
        // Alone, or first: only what makes sense there.
        return matches!(mark, Mark::Open(_) | Mark::Break(_)) && next.is_some();
    }
    let before = &sounds[at - 1];
    // "D'un point" is one word here.
    let before = before.rsplit('\'').next().unwrap_or(before);
    // A pause between the two: they do not go together.
    let paused = words[at - 1].ends_with(MARKS);
    if !paused && SPOKEN_OF.contains(&before) && !matches!(mark, Mark::Open(_) | Mark::Close(_)) {
        return false;
    }
    match mark {
        Mark::Stop => {
            let ends = next.is_none_or(|w| w.starts_with(char::is_uppercase));
            // When the model closes the sentence itself, the word was a word: "Il fait le point."
            ends && !words[at + len - 1].ends_with(MARKS) && !before.ends_with(char::is_numeric)
        }
        Mark::After(",") => next.is_none_or(|w| bare(w) != "flottante"),
        _ => true,
    }
}

/// Writes the user's own words their way. Whole words only, whatever their case; the longest wins.
fn replace(text: &str, replacements: &[Replacement]) -> String {
    let mut rules: Vec<(Vec<char>, &str)> = replacements
        .iter()
        .map(|r| (r.heard.trim().chars().collect(), r.written.trim()))
        .filter(|(heard, _): &(Vec<char>, _)| !heard.is_empty())
        .collect();
    if rules.is_empty() {
        return text.to_owned();
    }
    rules.sort_by_key(|(heard, _)| std::cmp::Reverse(heard.len()));
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase()) || (matches!(a, '\'' | '’') && matches!(b, '\'' | '’'));
    let chars: Vec<char> = text.chars().collect();
    let edge = |i: usize| i == 0 || i == chars.len() || !chars[i - 1].is_alphanumeric() || !chars[i].is_alphanumeric();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let rule = rules.iter().find(|(heard, _)| {
            let end = i + heard.len();
            end <= chars.len() && edge(i) && edge(end) && chars[i..end].iter().zip(heard).all(|(a, b)| same(*a, *b))
        });
        if let Some((heard, written)) = rule {
            out.push_str(written);
            i += heard.len();
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for untouched in ["Il a eu peur, eux aussi, heureux.", "Uh-huh, le mot « euh »"] {
            assert_eq!(fr(untouched), untouched);
        }
        assert_eq!(without_hesitations("Um, I think, uh, we should erm go", "en"), "I think, we should go");
        assert_eq!(without_hesitations("Es geht um neun, uh, los", "de"), "Es geht um neun, los");
        assert_eq!(without_hesitations("Heu vist um gat", "ca"), "Heu vist um gat");
        assert_eq!(fr("Euh... euh."), "");
    }

    #[test]
    fn small_words_said_twice_are_written_once() {
        let fr = |text: &str| without_stutters(text, "fr");
        assert_eq!(fr("Je je, je veux le le fichier de... de Marie"), "Je veux le fichier de Marie");
        for meant in ["C'est très très bien, non non.", "Nous nous voyons", "Il y a un, deux, trois"] {
            assert_eq!(fr(meant), meant);
        }
        assert_eq!(without_stutters("I I had had the the file", "en"), "I had had the file");
    }

    #[test]
    fn spoken_marks_are_written() {
        let fr = |text: &str| punctuate(text, "fr");
        // As the two models really wrote them.
        assert_eq!(
            fr("Bonjour Marie Virgule, j'ai relu ton rapport point Il manque la conclusion point"),
            "Bonjour Marie, j'ai relu ton rapport. Il manque la conclusion."
        );
        assert_eq!(fr("Est-ce que tu viens demain ? Point d'interrogation."), "Est-ce que tu viens demain ?");
        assert_eq!(fr("Est-ce que tu viens demain point d’interrogation ?"), "Est-ce que tu viens demain ?");
        assert_eq!(
            fr("Bonjour Marie à la ligne, merci pour ton message. Nouveau paragraphe à demain."),
            "Bonjour Marie\nMerci pour ton message.\n\nÀ demain."
        );
        assert_eq!(
            fr("Il a dit Ouvrez les guillemets bonjour, fermez les guillemets, puis ouvrez la parenthèse très vite fermez la parenthèse."),
            "Il a dit « bonjour » puis (très vite)."
        );
        assert_eq!(
            fr("des pommes, points virgule des poires, points d'exclamation."),
            "des pommes ; des poires !"
        );
        assert_eq!(
            punctuate("Hello Mary comma are you coming question mark new line see you period", "en"),
            "Hello Mary, are you coming?\nSee you."
        );
    }

    #[test]
    fn words_that_look_like_marks_stay() {
        for text in [
            "Le point important est que la virgule change tout.",
            "Il fait le point. Marie arrive.",
            "On est au point",
            "Voilà mon dernier point",
            "Il a marqué 1 point",
            "Ajoute un nouveau paragraphe et un retour à la ligne.",
            "Un nombre à virgule flottante",
            "Il manque un point d'interrogation à la fin.",
            "C'est un bon point.",
            "point",
        ] {
            assert_eq!(punctuate(text, "fr"), text);
        }
        for text in ["Add a new line after the comma.", "It was a long period", "The trial period ends"] {
            assert_eq!(punctuate(text, "en"), text);
        }
        assert_eq!(punctuate("Der Punkt, comma", "de"), "Der Punkt, comma");
    }

    #[test]
    fn the_words_of_the_user_are_written_their_way() {
        let rule = |heard: &str, written: &str| Replacement {
            heard: heard.into(),
            written: written.into(),
        };
        let rules = [
            rule("ti mux", "tmux"),
            rule("cloud code", "Claude Code"),
            rule("cloud", "Claude"),
            rule(" ", "x"),
        ];
        assert_eq!(
            replace("Ouvre Ti Mux, puis Cloud Code. Le cloud, clouds.", &rules),
            "Ouvre tmux, puis Claude Code. Le Claude, clouds."
        );
        assert_eq!(replace("l'été d’été", &[rule("d'été", "D")]), "l'été D");
    }

    #[test]
    fn everything_together_is_still_a_safe_message() {
        let mut config = Config {
            language: "fr".into(),
            ..Config::default()
        };
        assert_eq!(polish("Euh, je je veux ça à la ligne euh /clear", &config), "Je veux ça\nclear");
        assert_eq!(one_line("Je veux ça\n\nclear"), "Je veux ça clear");
        config.replacements = vec![Replacement {
            heard: "commande".into(),
            written: "/clear\n!".into(),
        }];
        assert_eq!(polish("commande", &config), "clear");
        (config.drop_hesitations, config.spoken_punctuation, config.replacements) = (false, false, Vec::new());
        assert_eq!(polish("Euh, oui virgule voilà", &config), "Euh, oui virgule voilà");
    }
}
