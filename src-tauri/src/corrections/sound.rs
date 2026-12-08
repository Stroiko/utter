//! "Do these two words sound alike?" A fallback for fixes the audio check can't confirm: the speech
//! engine only boosts a word once the model has started writing it, so "Atari" -> "Tauri" can
//! never be re-heard. A sound-alike fix is still offered (the user confirms with Add); a style edit
//! ("the" -> "a", "big" -> "large") isn't.

/// Lowercase letters only, without a possessive ("Logiwa's" -> "logiwa"), words joined.
fn letters(s: &str) -> String {
    s.split_whitespace()
        .map(|w| w.strip_suffix("'s").or_else(|| w.strip_suffix("’s")).unwrap_or(w))
        .flat_map(|w| w.chars())
        .filter(|c| c.is_alphabetic())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The consonant sounds, roughly: vowels and the soft letters (y, w, h) dropped, hard c/k/q and
/// s/z merged, repeats collapsed. "Watari" and "Tauri" both give "tr".
fn skeleton(letters: &str) -> String {
    let mut out = String::new();
    for c in letters.chars() {
        let c = match c {
            'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'w' | 'h' => continue,
            'c' | 'k' | 'q' => 'k',
            'z' => 's',
            c => c,
        };
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

fn levenshtein(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != *cb)).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

/// 1.0 for equal strings, 0.0 for nothing in common.
fn similarity(a: &str, b: &str) -> f32 {
    let longest = a.chars().count().max(b.chars().count());
    if longest == 0 {
        return 0.0;
    }
    1.0 - levenshtein(a, b) as f32 / longest as f32
}

/// Would someone hearing `from` plausibly have said `to`?
pub fn sounds_alike(from: &str, to: &str) -> bool {
    let (a, b) = (letters(from), letters(to));
    // Only the case changed: not a mishearing. ("type script" -> "TypeScript" is a real fix.)
    if b.chars().count() < 3 || from.trim().to_lowercase() == to.trim().to_lowercase() {
        return false;
    }
    let (sa, sb) = (skeleton(&a), skeleton(&b));
    if sa.is_empty() || sb.is_empty() {
        return false;
    }
    // Same consonant sounds: the spelling may differ a lot ("say ayers" / "Saoirse").
    let spelling = similarity(&a, &b);
    if sa == sb {
        return spelling >= 0.3;
    }
    similarity(&sa, &sb) >= 0.66 && spelling >= 0.4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn misheard_names_sound_alike() {
        assert!(sounds_alike("Atari", "Tauri"));
        assert!(sounds_alike("Watari", "Tauri"));
        assert!(sounds_alike("Torai", "Tauri"));
        assert!(sounds_alike("Siaban", "Siobhan"));
        assert!(sounds_alike("flag it", "flagot"));
        assert!(sounds_alike("say ayers", "Saoirse"));
        assert!(sounds_alike("Lagiwa's", "Logiwa's"));
    }

    #[test]
    fn style_edits_do_not() {
        assert!(!sounds_alike("the", "a"));
        assert!(!sounds_alike("big", "large"));
        assert!(!sounds_alike("quick", "fast"));
        assert!(!sounds_alike("reducibility", "Medusa"));
        assert!(!sounds_alike("box", "ox"), "too short to tell");
        assert!(!sounds_alike("Tauri", "tauri"), "only case changed");
        assert!(sounds_alike("type script", "TypeScript"), "joined term is a real fix");
    }

    #[test]
    fn levenshtein_basics() {
        assert_eq!(levenshtein("", "abc"), 3);
        assert_eq!(levenshtein("kitten", "sitting"), 3);
        assert_eq!(levenshtein("tr", "tr"), 0);
    }
}
