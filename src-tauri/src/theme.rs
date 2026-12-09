//! Themes: a theme is three colours (primary = accent, secondary = page, tertiary = sidebar,
//! optional). Ready-made themes carry hand-tuned colours; a custom theme's full set is worked out
//! from its three, keeping text readable (WCAG AA, 4.5:1) whatever colours were picked.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// `#rrggbb` only.
    pub fn parse(s: &str) -> Option<Rgb> {
        let h = s.strip_prefix('#')?;
        if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        Some(Rgb(byte(0)?, byte(2)?, byte(4)?))
    }

    pub fn hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    /// As a Windows COLORREF (0x00BBGGRR).
    pub fn colorref(&self) -> u32 {
        (self.2 as u32) << 16 | (self.1 as u32) << 8 | self.0 as u32
    }

    fn luminance(&self) -> f64 {
        let lin = |c: u8| {
            let c = c as f64 / 255.0;
            if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(self.0) + 0.7152 * lin(self.1) + 0.0722 * lin(self.2)
    }

    /// `t` of the way from `self` to `other`.
    fn mix(&self, other: Rgb, t: f64) -> Rgb {
        let m = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * t).round().clamp(0.0, 255.0) as u8;
        Rgb(m(self.0, other.0), m(self.1, other.1), m(self.2, other.2))
    }
}

/// WCAG contrast ratio, 1.0 to 21.0.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (a.luminance(), b.luminance());
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Readable text: WCAG AA for body text.
const READABLE: f64 = 4.5;
const BLACK: Rgb = Rgb(0, 0, 0);
const WHITE: Rgb = Rgb(255, 255, 255);

fn min_contrast(fg: Rgb, backgrounds: &[Rgb]) -> f64 {
    backgrounds.iter().map(|b| contrast(fg, *b)).fold(f64::MAX, f64::min)
}

/// Black or white, whichever reads better on `bg`.
fn ink_for(bg: Rgb) -> Rgb {
    if contrast(BLACK, bg) >= contrast(WHITE, bg) { BLACK } else { WHITE }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Theme {
    Preset { id: String },
    Custom { primary: String, secondary: String, tertiary: Option<String> },
}

impl Default for Theme {
    fn default() -> Self {
        Theme::Preset { id: "cream".into() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tokens(pub Vec<(&'static str, String)>);

impl Tokens {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PresetInfo {
    pub id: &'static str,
    pub name: &'static str,
    /// Primary, secondary, tertiary, for the swatches in Settings.
    pub swatches: [String; 3],
}

/// Ready-made themes. Cream and Dark are hand-tuned; the others are worked out like a custom
/// theme from their three colours.
const PRESETS: [(&str, &str, [&str; 3]); 4] = [
    ("cream", "Cream", ["#c47f17", "#f4e7d0", "#ebdabd"]),
    ("dark", "Dark", ["#f0b44c", "#191723", "#211e2c"]),
    ("sage", "Sage", ["#3f7a55", "#e8eee3", "#dbe4d4"]),
    ("midnight", "Midnight", ["#5fb0e8", "#0f1a2a", "#142338"]),
];

pub fn presets() -> Vec<PresetInfo> {
    PRESETS
        .iter()
        .map(|(id, name, [p, s, t])| PresetInfo { id, name, swatches: [p.to_string(), s.to_string(), t.to_string()] })
        .collect()
}

fn fixed(pairs: [(&'static str, &str); 18]) -> Tokens {
    Tokens(pairs.iter().map(|(n, v)| (*n, v.to_string())).collect())
}

/// The approved cream palette, exactly.
fn cream() -> Tokens {
    fixed([
        ("--ink", "#f4e7d0"),
        ("--sidebar", "#ebdabd"),
        ("--surface", "#faf1e1"),
        ("--line", "#e0ccaa"),
        ("--text", "#30261a"),
        ("--muted", "#6e5a3e"),
        ("--honey", "#c47f17"),
        ("--honey-soft", "#edd3a2"),
        ("--honey-soft-text", "#3a2405"),
        ("--honey-text", "#8a5608"),
        ("--honey-ink", "#2e1c03"),
        ("--danger", "#b3261e"),
        ("--danger-ink", "#ffffff"),
        ("--danger-surface", "#f8e0da"),
        ("--scrollbar", "#d6bf98"),
        ("--scrollbar-hover", "#bfa275"),
        ("--focus", "#c47f17"),
        ("--scheme", "light"),
    ])
}

/// Utter's original dark look.
fn dark() -> Tokens {
    fixed([
        ("--ink", "#191723"),
        ("--sidebar", "#211e2c"),
        ("--surface", "#25212f"),
        ("--line", "#322e42"),
        ("--text", "#ede9f5"),
        ("--muted", "#a39db5"),
        ("--honey", "#f0b44c"),
        ("--honey-soft", "#3b3022"),
        ("--honey-soft-text", "#f6cf86"),
        ("--honey-text", "#f0b44c"),
        ("--honey-ink", "#2a1d05"),
        ("--danger", "#ff8f8f"),
        ("--danger-ink", "#2a0b0b"),
        ("--danger-surface", "#2b1d26"),
        ("--scrollbar", "#3a3550"),
        ("--scrollbar-hover", "#4d4766"),
        ("--focus", "#f0b44c"),
        ("--scheme", "dark"),
    ])
}

/// Steps `color` toward `target` until it reaches `ratio` on every background (or is `target`).
fn until_contrast(color: Rgb, target: Rgb, backgrounds: &[Rgb], ratio: f64) -> Rgb {
    (0..=20).map(|i| color.mix(target, i as f64 / 20.0)).find(|c| min_contrast(*c, backgrounds) >= ratio).unwrap_or(target)
}

fn until_readable(color: Rgb, target: Rgb, backgrounds: &[Rgb]) -> Rgb {
    until_contrast(color, target, backgrounds, READABLE)
}

/// An accent this close to the page would make buttons vanish.
const VISIBLE: f64 = 1.8;

/// A full theme from three colours. Text is black-ish or white-ish, whichever reads best, and backs
/// off toward pure black/white until it reads; a sidebar colour that would make it unreadable is
/// pulled toward the page; an accent that matches the page is nudged until it shows.
fn derive(primary: Rgb, page: Rgb, sidebar: Option<Rgb>) -> Tokens {
    let light = contrast(BLACK, page) >= contrast(WHITE, page);
    let extreme = if light { BLACK } else { WHITE };
    // Cards: lighter than the page on most themes; on a near-white page, a touch darker.
    let surface = if !light {
        page.mix(WHITE, 0.07)
    } else if page.luminance() > 0.85 {
        page.mix(BLACK, 0.03)
    } else {
        page.mix(WHITE, 0.4)
    };
    // On mid-tone pages a card shaded the usual way can leave no readable text colour: shade it the
    // other way (away from the text) instead.
    let away = if light { WHITE } else { BLACK };
    let surface = if contrast(extreme, surface) < READABLE + 0.2 { page.mix(away, 0.07) } else { surface };
    let tinted = if light { BLACK.mix(page, 0.12) } else { WHITE.mix(page, 0.1) };
    let text = until_readable(tinted, extreme, &[page, surface]);
    let mut sidebar = sidebar.unwrap_or_else(|| if light { page.mix(BLACK, 0.05) } else { page.mix(WHITE, 0.04) });
    for _ in 0..20 {
        if min_contrast(text, &[sidebar]) >= READABLE {
            break;
        }
        sidebar = sidebar.mix(page, 0.25);
    }
    if min_contrast(text, &[sidebar]) < READABLE {
        sidebar = page;
    }
    let surfaces = [page, surface, sidebar];
    let muted = (0..=10)
        .map(|i| text.mix(page, 0.45 - i as f64 * 0.045))
        .find(|c| min_contrast(*c, &surfaces) >= READABLE)
        .unwrap_or(text);
    let accent = until_contrast(primary, text, &[page, surface], VISIBLE);
    let honey_text = until_readable(accent, text, &[page, surface]);
    let honey_soft = page.mix(accent, 0.35);
    let honey_soft = if honey_soft == page { page.mix(text, 0.12) } else { honey_soft };
    let honey_soft_text = until_readable(text, ink_for(honey_soft), &[honey_soft]);
    let danger = if light { Rgb(0xb3, 0x26, 0x1e) } else { Rgb(0xff, 0x8f, 0x8f) };
    let danger = until_readable(danger, text, &[page, surface]);
    Tokens(vec![
        ("--ink", page.hex()),
        ("--sidebar", sidebar.hex()),
        ("--surface", surface.hex()),
        ("--line", page.mix(text, 0.15).hex()),
        ("--text", text.hex()),
        ("--muted", muted.hex()),
        ("--honey", accent.hex()),
        ("--honey-soft", honey_soft.hex()),
        ("--honey-soft-text", honey_soft_text.hex()),
        ("--honey-text", honey_text.hex()),
        ("--honey-ink", ink_for(accent).hex()),
        ("--danger", danger.hex()),
        ("--danger-ink", ink_for(danger).hex()),
        ("--danger-surface", page.mix(danger, 0.14).hex()),
        ("--scrollbar", page.mix(text, 0.2).hex()),
        ("--scrollbar-hover", page.mix(text, 0.32).hex()),
        ("--focus", until_readable(accent, text, &[page]).hex()),
        ("--scheme", (if light { "light" } else { "dark" }).to_string()),
    ])
}

/// A known preset, or colours that all look like `#rrggbb` (sidebar may be blank).
pub fn is_valid(theme: &Theme) -> bool {
    match theme {
        Theme::Preset { id } => PRESETS.iter().any(|(pid, ..)| pid == id),
        Theme::Custom { primary, secondary, tertiary } => {
            Rgb::parse(primary).is_some()
                && Rgb::parse(secondary).is_some()
                && tertiary.as_deref().is_none_or(|t| t.is_empty() || Rgb::parse(t).is_some())
        }
    }
}

/// Every colour a window needs for `theme`. Anything unknown or malformed gives Cream.
pub fn tokens(theme: &Theme) -> Tokens {
    if !is_valid(theme) {
        return cream();
    }
    match theme {
        Theme::Preset { id } => match id.as_str() {
            "cream" => cream(),
            "dark" => dark(),
            other => match PRESETS.iter().find(|(pid, ..)| *pid == other) {
                Some((_, _, [p, s, t])) => derive(Rgb::parse(p).unwrap(), Rgb::parse(s).unwrap(), Rgb::parse(t)),
                None => cream(),
            },
        },
        Theme::Custom { primary, secondary, tertiary } => {
            let tertiary = match tertiary.as_deref() {
                None | Some("") => Some(None),
                Some(t) => Rgb::parse(t).map(Some),
            };
            match (Rgb::parse(primary), Rgb::parse(secondary), tertiary) {
                (Some(p), Some(s), Some(t)) => derive(p, s, t),
                _ => cream(),
            }
        }
    }
}

/// The page colour for `theme` (window background before the page loads, Windows title strip).
pub fn page_color(theme: &Theme) -> Rgb {
    Rgb::parse(tokens(theme).get("--ink").unwrap_or("#f4e7d0")).unwrap_or(Rgb(0xf4, 0xe7, 0xd0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(t: &Tokens, name: &str) -> Rgb {
        Rgb::parse(t.get(name).unwrap_or_else(|| panic!("missing {name}"))).unwrap()
    }

    fn custom(primary: &str, secondary: &str, tertiary: Option<&str>) -> Theme {
        Theme::Custom { primary: primary.into(), secondary: secondary.into(), tertiary: tertiary.map(String::from) }
    }

    #[test]
    fn rgb_parse_and_colorref() {
        assert_eq!(Rgb::parse("#f4e7d0"), Some(Rgb(0xf4, 0xe7, 0xd0)));
        assert_eq!(Rgb::parse("#F4E7D0"), Some(Rgb(0xf4, 0xe7, 0xd0)));
        assert_eq!(Rgb::parse("f4e7d0"), None);
        assert_eq!(Rgb::parse("#f4e7d"), None);
        assert_eq!(Rgb::parse("#gggggg"), None);
        assert_eq!(Rgb(0xf4, 0xe7, 0xd0).hex(), "#f4e7d0");
        assert_eq!(Rgb(0xf4, 0xe7, 0xd0).colorref(), 0x00d0_e7f4);
        assert!((contrast(Rgb(0, 0, 0), Rgb(255, 255, 255)) - 21.0).abs() < 0.01);
    }

    #[test]
    fn cream_preset_matches_the_approved_palette() {
        let t = tokens(&Theme::default());
        for (name, value) in [
            ("--ink", "#f4e7d0"),
            ("--sidebar", "#ebdabd"),
            ("--surface", "#faf1e1"),
            ("--line", "#e0ccaa"),
            ("--text", "#30261a"),
            ("--muted", "#6e5a3e"),
            ("--honey", "#c47f17"),
            ("--honey-soft", "#edd3a2"),
            ("--honey-text", "#8a5608"),
            ("--honey-ink", "#2e1c03"),
            ("--danger", "#b3261e"),
        ] {
            assert_eq!(t.get(name), Some(value), "{name}");
        }
    }

    #[test]
    fn every_preset_has_every_token() {
        let names = tokens(&Theme::default()).0.iter().map(|(n, _)| *n).collect::<Vec<_>>();
        for p in presets() {
            let t = tokens(&Theme::Preset { id: p.id.into() });
            assert_eq!(t.0.iter().map(|(n, _)| *n).collect::<Vec<_>>(), names, "{}", p.id);
        }
        assert!(presets().len() >= 4);
    }

    #[test]
    fn custom_text_is_readable_on_every_surface() {
        for secondary in ["#ffffff", "#000000", "#f4e7d0", "#1e3a5f", "#7f7f7f", "#777777", "#737373", "#707070"] {
            for primary in ["#ff0000", "#ffff00", "#000080", "#7f7f7f"] {
                for tertiary in [None, Some("#ff00ff"), Some("#101010")] {
                    let t = tokens(&custom(primary, secondary, tertiary));
                    let ctx = format!("{primary} on {secondary}, sidebar {tertiary:?}");
                    for surface in ["--ink", "--surface", "--sidebar"] {
                        for fg in ["--text", "--muted"] {
                            let c = contrast(rgb(&t, fg), rgb(&t, surface));
                            assert!(c >= 4.5, "{fg} on {surface}: {c:.2} ({ctx})");
                        }
                    }
                    for surface in ["--ink", "--surface"] {
                        let c = contrast(rgb(&t, "--honey-text"), rgb(&t, surface));
                        assert!(c >= 4.5, "--honey-text on {surface}: {c:.2} ({ctx})");
                    }
                    assert!(contrast(rgb(&t, "--honey-ink"), rgb(&t, "--honey")) >= 4.5, "on-accent text ({ctx})");
                    assert!(contrast(rgb(&t, "--danger-ink"), rgb(&t, "--danger")) >= 4.5, "on-danger text ({ctx})");
                    assert!(contrast(rgb(&t, "--honey-soft-text"), rgb(&t, "--honey-soft")) >= 4.5, "active nav ({ctx})");
                }
            }
        }
    }

    #[test]
    fn every_preset_is_readable() {
        for p in presets() {
            let t = tokens(&Theme::Preset { id: p.id.into() });
            for surface in ["--ink", "--surface", "--sidebar"] {
                for fg in ["--text", "--muted"] {
                    let c = contrast(rgb(&t, fg), rgb(&t, surface));
                    assert!(c >= 4.5, "{}: {fg} on {surface}: {c:.2}", p.id);
                }
            }
            for (fg, bg) in [("--honey-text", "--ink"), ("--honey-ink", "--honey"), ("--honey-soft-text", "--honey-soft"), ("--danger-ink", "--danger")] {
                let c = contrast(rgb(&t, fg), rgb(&t, bg));
                assert!(c >= 4.5, "{}: {fg} on {bg}: {c:.2}", p.id);
            }
        }
    }

    #[test]
    fn cards_stand_apart_from_the_page() {
        for secondary in ["#ffffff", "#000000", "#f4e7d0", "#1e3a5f"] {
            let t = tokens(&custom("#c47f17", secondary, None));
            assert_ne!(t.get("--surface"), t.get("--ink"), "{secondary}");
            assert_ne!(t.get("--line"), t.get("--ink"), "{secondary}");
        }
    }

    #[test]
    fn an_accent_the_same_as_the_page_still_shows() {
        for c in ["#f4e7d0", "#1e3a5f", "#777777"] {
            let t = tokens(&custom(c, c, None));
            assert!(contrast(rgb(&t, "--honey"), rgb(&t, "--ink")) >= 1.8, "{c}");
            assert_ne!(t.get("--honey-soft"), t.get("--ink"), "{c}");
        }
    }

    #[test]
    fn a_readable_sidebar_pick_is_kept() {
        let t = tokens(&custom("#c47f17", "#f4e7d0", Some("#c9b48c")));
        assert_eq!(t.get("--sidebar"), Some("#c9b48c"));
    }

    #[test]
    fn validity() {
        assert!(is_valid(&Theme::default()));
        assert!(is_valid(&custom("#ff0000", "#ffffff", None)));
        assert!(!is_valid(&custom("#fff", "#ffffff", None)));
        assert!(!is_valid(&Theme::Preset { id: "nope".into() }));
    }

    #[test]
    fn scheme_follows_the_page() {
        assert_eq!(tokens(&Theme::default()).get("--scheme"), Some("light"));
        assert_eq!(tokens(&Theme::Preset { id: "midnight".into() }).get("--scheme"), Some("dark"));
        assert_eq!(tokens(&custom("#c47f17", "#ffffff", None)).get("--scheme"), Some("light"));
        assert_eq!(tokens(&custom("#c47f17", "#000000", None)).get("--scheme"), Some("dark"));
    }

    #[test]
    fn blank_tertiary_derives_a_sidebar() {
        let t = tokens(&custom("#c47f17", "#f4e7d0", None));
        assert_ne!(t.get("--sidebar"), t.get("--ink"));
        let t = tokens(&custom("#c47f17", "#f4e7d0", Some("#ddccaa")));
        assert_eq!(t.get("--sidebar"), Some("#ddccaa"));
    }

    #[test]
    fn bad_input_falls_back_to_cream() {
        let cream = tokens(&Theme::default());
        assert_eq!(tokens(&Theme::Preset { id: "nope".into() }), cream);
        assert_eq!(tokens(&custom("red", "#ffffff", None)), cream);
        assert_eq!(tokens(&custom("#ff0000", "#fff", None)), cream);
        assert_eq!(tokens(&custom("#ff0000", "#ffffff", Some("bad"))), cream);
    }
}
