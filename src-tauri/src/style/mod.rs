//! Style: the tone of pasted text, picked per kind of app (chat with friends, work chat, email,
//! everything else). Rule-based, so it works with no AI cleanup and no network: it only changes
//! capitals and end punctuation, never the words.

use serde::{Deserialize, Serialize};

/// The kind of app the text is going into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Personal,
    Work,
    Email,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// Capitals and full punctuation: the transcript as it comes.
    #[default]
    Formal,
    /// Capitals, no full stop at the end.
    Casual,
    /// No capitals, no full stop at the end. Only offered for personal messages.
    VeryCasual,
    /// Ends on an exclamation mark instead of a full stop.
    Excited,
}

/// The tone chosen for each kind of app. Formal everywhere until the user picks otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Styles {
    pub personal: Tone,
    pub work: Tone,
    pub email: Tone,
    pub other: Tone,
}

impl Styles {
    pub fn tone(&self, category: Category) -> Tone {
        match category {
            Category::Personal => self.personal,
            Category::Work => self.work,
            Category::Email => self.email,
            Category::Other => self.other,
        }
    }

    /// Sets one category's tone. Very casual is only for personal messages.
    pub fn set(&mut self, category: Category, tone: Tone) -> anyhow::Result<()> {
        if tone == Tone::VeryCasual && category != Category::Personal {
            anyhow::bail!("Very casual is only for personal messages");
        }
        match category {
            Category::Personal => self.personal = tone,
            Category::Work => self.work = tone,
            Category::Email => self.email = tone,
            Category::Other => self.other = tone,
        }
        Ok(())
    }

    /// Stored values that break the rule above (hand-edited database) fall back to Formal.
    pub fn sanitized(mut self) -> Self {
        for tone in [&mut self.work, &mut self.email, &mut self.other] {
            if *tone == Tone::VeryCasual {
                *tone = Tone::Formal;
            }
        }
        self
    }
}

/// Desktop apps by process file name (lowercase).
const PERSONAL_APPS: &[&str] = &[
    "whatsapp.exe",
    "whatsapp.root.exe",
    "telegram.exe",
    "discord.exe",
    "signal.exe",
    "messenger.exe",
    "phoneexperiencehost.exe",
];
const WORK_APPS: &[&str] = &["slack.exe", "ms-teams.exe", "teams.exe", "zoom.exe", "mattermost.exe", "webex.exe"];
const EMAIL_APPS: &[&str] = &[
    "outlook.exe",
    "olk.exe",
    "hxoutlook.exe",
    "thunderbird.exe",
    "mailbird.exe",
    "mailclient.exe",
    "superhuman.exe",
    "spark.exe",
    "postbox.exe",
];
const BROWSERS: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "arc.exe",
    "opera.exe",
    "vivaldi.exe",
];

/// Web apps by the site name in the tab title (lowercase), e.g. "Inbox (3) - me@x.com - Gmail".
const PERSONAL_SITES: &[&str] = &["whatsapp", "messenger", "discord", "telegram web", "telegram", "instagram"];
const WORK_SITES: &[&str] = &["slack", "microsoft teams", "google chat"];
const EMAIL_SITES: &[&str] = &["gmail", "outlook", "yahoo mail", "proton mail", "fastmail", "superhuman"];

/// Which kind of app the text goes into, from the process name and (for browsers) the window title.
pub fn categorize(process: Option<&str>, title: Option<&str>) -> Category {
    let Some(process) = process.map(str::to_ascii_lowercase) else { return Category::Other };
    let process = process.as_str();
    if PERSONAL_APPS.contains(&process) {
        return Category::Personal;
    }
    if WORK_APPS.contains(&process) {
        return Category::Work;
    }
    if EMAIL_APPS.contains(&process) {
        return Category::Email;
    }
    if BROWSERS.contains(&process) {
        if let Some(title) = title {
            return categorize_site(title);
        }
    }
    Category::Other
}

/// Browser titles are "page - site - Browser" or "page | site". A part must be the site's name
/// exactly (after dropping an unread count like "(3) "), so "Slack tips - YouTube" stays Other.
fn categorize_site(title: &str) -> Category {
    let lower = title.to_lowercase().replace(['\u{2013}', '\u{2014}'], "-");
    let parts: Vec<&str> = lower.split('|').flat_map(|p| p.split(" - ")).map(|p| strip_count(p.trim())).collect();
    let has = |sites: &[&str]| parts.iter().any(|p| sites.contains(p));
    if has(EMAIL_SITES) {
        Category::Email
    } else if has(WORK_SITES) {
        Category::Work
    } else if has(PERSONAL_SITES) {
        Category::Personal
    } else {
        Category::Other
    }
}

/// "(3) WhatsApp" → "whatsapp"
fn strip_count(part: &str) -> &str {
    if let Some(rest) = part.strip_prefix('(') {
        if let Some((n, after)) = rest.split_once(')') {
            if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '+') {
                return after.trim_start();
            }
        }
    }
    part
}

/// Applies `tone` to a transcript. `keep` are words whose capitals stay in Very casual
/// (the user's dictionary: names and product words they spelled on purpose).
pub fn apply(text: &str, tone: Tone, keep: &[String]) -> String {
    match tone {
        Tone::Formal => text.to_string(),
        Tone::Casual => drop_final_stop(text).to_string(),
        Tone::VeryCasual => lowercase(drop_final_stop(text), keep),
        Tone::Excited => excite(text),
    }
}

/// Removes one full stop at the very end. An ellipsis is kept: it's said on purpose.
fn drop_final_stop(text: &str) -> &str {
    let trimmed = text.trim_end();
    match trimmed.strip_suffix('.') {
        Some(rest) if !rest.ends_with('.') => rest,
        _ => trimmed,
    }
}

fn excite(text: &str) -> String {
    let trimmed = text.trim_end();
    match trimmed.strip_suffix('.') {
        Some(rest) if !rest.ends_with('.') => format!("{rest}!"),
        _ => trimmed.to_string(),
    }
}

/// Lowercases capitalised words ("Hey", "I'm", "Monday"). Acronyms ("API"), mixed case
/// ("iPhone") and dictionary words keep their capitals.
fn lowercase(text: &str, keep: &[String]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        out.push_str(&lower_word(word, keep));
        word.clear();
    };
    for c in text.chars() {
        if c.is_alphanumeric() || c == '\'' || c == '\u{2019}' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn lower_word(word: &str, keep: &[String]) -> String {
    let letters: Vec<char> = word.chars().filter(|c| c.is_alphabetic()).collect();
    let Some(first) = letters.first() else { return word.to_string() };
    let title_case = first.is_uppercase() && letters[1..].iter().all(|c| !c.is_uppercase());
    let kept = keep.iter().any(|k| k == word || word.starts_with(&format!("{k}'")) || word.starts_with(&format!("{k}\u{2019}")));
    if !title_case || kept {
        return word.to_string();
    }
    let mut chars = word.chars();
    let head: String = chars.next().map(|c| c.to_lowercase().collect()).unwrap_or_default();
    head + chars.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_apps_are_categorized_by_process_name_any_case() {
        assert_eq!(categorize(Some("WhatsApp.exe"), None), Category::Personal);
        assert_eq!(categorize(Some("Discord.exe"), None), Category::Personal);
        assert_eq!(categorize(Some("slack.exe"), None), Category::Work);
        assert_eq!(categorize(Some("ms-teams.exe"), None), Category::Work);
        assert_eq!(categorize(Some("OUTLOOK.EXE"), None), Category::Email);
        assert_eq!(categorize(Some("olk.exe"), None), Category::Email);
        assert_eq!(categorize(Some("Code.exe"), Some("Slack - Visual Studio Code")), Category::Other);
        assert_eq!(categorize(None, None), Category::Other);
    }

    #[test]
    fn browser_tabs_are_categorized_by_site_name_in_the_title() {
        let chrome = |t: &str| categorize(Some("chrome.exe"), Some(t));
        assert_eq!(chrome("Inbox (3) - me@example.com - Gmail - Google Chrome"), Category::Email);
        assert_eq!(chrome("Mail - Sam Lee - Outlook - Google Chrome"), Category::Email);
        assert_eq!(chrome("general (Channel) - Acme - Slack - Google Chrome"), Category::Work);
        assert_eq!(chrome("Chat | Sam Lee | Microsoft Teams - Google Chrome"), Category::Work);
        assert_eq!(chrome("(2) WhatsApp - Google Chrome"), Category::Personal);
        assert_eq!(chrome("#general | Friends - Discord - Google Chrome"), Category::Personal);
        assert_eq!(categorize(Some("msedge.exe"), Some("Inbox - Gmail - Work - Microsoft\u{200b} Edge")), Category::Email);
    }

    #[test]
    fn a_site_name_inside_a_page_title_does_not_count() {
        let chrome = |t: &str| categorize(Some("chrome.exe"), Some(t));
        assert_eq!(chrome("Slack tips for teams - YouTube - Google Chrome"), Category::Other);
        assert_eq!(chrome("Why I quit Gmail - Medium - Google Chrome"), Category::Other);
        assert_eq!(categorize(Some("chrome.exe"), None), Category::Other);
    }

    const TEXT: &str = "Hey, are you free for lunch tomorrow? I'm thinking 12 at Luigi's.";

    #[test]
    fn formal_leaves_the_transcript_alone() {
        assert_eq!(apply(TEXT, Tone::Formal, &[]), TEXT);
    }

    #[test]
    fn casual_drops_only_the_final_full_stop() {
        assert_eq!(apply(TEXT, Tone::Casual, &[]), "Hey, are you free for lunch tomorrow? I'm thinking 12 at Luigi's");
        assert_eq!(apply("Sounds good. See you then.", Tone::Casual, &[]), "Sounds good. See you then");
        assert_eq!(apply("Are you coming?", Tone::Casual, &[]), "Are you coming?");
        assert_eq!(apply("Well...", Tone::Casual, &[]), "Well...");
    }

    #[test]
    fn very_casual_has_no_capitals_or_final_stop() {
        assert_eq!(
            apply(TEXT, Tone::VeryCasual, &[]),
            "hey, are you free for lunch tomorrow? i'm thinking 12 at luigi's"
        );
    }

    #[test]
    fn very_casual_keeps_acronyms_mixed_case_and_dictionary_words() {
        let keep = vec!["Claude".to_string()];
        assert_eq!(
            apply("Ask Claude about the API on my iPhone. Claude's fast.", Tone::VeryCasual, &keep),
            "ask Claude about the API on my iPhone. Claude's fast"
        );
    }

    #[test]
    fn excited_ends_on_an_exclamation_mark() {
        assert_eq!(apply(TEXT, Tone::Excited, &[]), "Hey, are you free for lunch tomorrow? I'm thinking 12 at Luigi's!");
        assert_eq!(apply("Are you coming?", Tone::Excited, &[]), "Are you coming?");
        assert_eq!(apply("Well...", Tone::Excited, &[]), "Well...");
    }

    #[test]
    fn very_casual_is_only_allowed_for_personal_messages() {
        let mut s = Styles::default();
        assert!(s.set(Category::Personal, Tone::VeryCasual).is_ok());
        assert!(s.set(Category::Work, Tone::VeryCasual).is_err());
        assert_eq!(s.work, Tone::Formal);
        let bad = Styles { personal: Tone::Casual, work: Tone::VeryCasual, email: Tone::Excited, other: Tone::VeryCasual };
        assert_eq!(bad.sanitized(), Styles { personal: Tone::Casual, work: Tone::Formal, email: Tone::Excited, other: Tone::Formal });
    }

    #[test]
    fn styles_default_to_formal_everywhere() {
        let s = Styles::default();
        for c in [Category::Personal, Category::Work, Category::Email, Category::Other] {
            assert_eq!(s.tone(c), Tone::Formal);
        }
    }
}
