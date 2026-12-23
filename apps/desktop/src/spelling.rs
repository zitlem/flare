//! Spell checking with the system's own checker, which has its dictionaries with it.

use serde::Serialize;

/// A word the checker does not know. Places are in UTF-16 units, as the interface counts.
#[derive(Debug, Serialize, PartialEq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct Mistake {
    pub start: usize,
    pub length: usize,
    pub word: String,
    pub guesses: Vec<String>,
}

/// Longer texts are only checked this far.
#[cfg(target_os = "macos")]
const MOST: usize = 500;

#[cfg(target_os = "macos")]
pub fn mistakes(text: &str) -> Result<Vec<Mistake>, String> {
    use objc2_app_kit::NSSpellChecker;
    use objc2_foundation::{NSRange, NSString};

    let checker = NSSpellChecker::sharedSpellChecker();
    // Texts may be in English, Russian, Spanish or anything else the system knows.
    checker.setAutomaticallyIdentifiesLanguages(true);
    let string = NSString::from_str(text);
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < units.len() && out.len() < MOST {
        let found = checker.checkSpellingOfString_startingAt(&string, at as isize);
        // Nothing more, or the search went round to the start.
        if found.length == 0 || found.location < at || found.location >= units.len() {
            break;
        }
        let end = (found.location + found.length).min(units.len());
        let range = NSRange::new(found.location, end - found.location);
        let guesses = checker
            .guessesForWordRange_inString_language_inSpellDocumentWithTag(range, &string, None, 0)
            .map(|list| list.iter().take(8).map(|g| g.to_string()).collect())
            .unwrap_or_default();
        out.push(Mistake {
            start: found.location,
            length: range.length,
            word: String::from_utf16_lossy(&units[found.location..end]),
            guesses,
        });
        at = end;
    }
    Ok(out)
}

#[cfg(not(target_os = "macos"))]
pub fn mistakes(_text: &str) -> Result<Vec<Mistake>, String> {
    Err("Spell checking uses the macOS checker and is not available on this system.".into())
}

#[tauri::command]
pub fn check_spelling(text: String) -> Result<Vec<Mistake>, String> {
    mistakes(&text)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_word_is_found_with_guesses() {
        let found = mistakes("We recieve the parcel.").unwrap_or_default();
        let words: Vec<&str> = found.iter().map(|m| m.word.as_str()).collect();
        assert_eq!(words, ["recieve"]);
        assert_eq!(found[0].start, 3);
        assert!(found[0].guesses.iter().any(|g| g == "receive"));
    }
}
