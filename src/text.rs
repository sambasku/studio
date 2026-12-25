//! Every text the window shows, kept in locales/ and looked up by name. A new language is one more file with the
//! same names plus a line in LANGUAGES; a name it lacks falls back to English.
use std::collections::HashMap;
use std::sync::LazyLock;

const LANGUAGES: &[(&str, &str)] = &[("en", include_str!("../locales/en.json"))];

type Texts = HashMap<String, String>;

static ENGLISH: LazyLock<Texts> = LazyLock::new(|| read(LANGUAGES[0].1));
/// $SAMBASKU_LANG picks another language until there is more than one to choose from in the settings.
static CHOSEN: LazyLock<Texts> = LazyLock::new(|| {
    let wanted = std::env::var("SAMBASKU_LANG").unwrap_or_default();
    LANGUAGES.iter().find(|(name, _)| *name == wanted).map(|(_, body)| read(body)).unwrap_or_default()
});

fn read(body: &str) -> Texts {
    let mut all: Texts = serde_json::from_str(body).expect("a locales/ file is one flat JSON object of texts");
    // the files speak of macOS; elsewhere keys and places have other names
    if !crate::system::MAC {
        let place: &[(&str, &str)] =
            if crate::system::WINDOWS { &[("Finder", "Explorer"), ("Trash", "Recycle Bin")] } else { &[("in Finder", "in its folder")] };
        for text in all.values_mut() {
            for (mac, here) in [("⌘⇧", "Ctrl+Shift+"), ("⌘", "Ctrl+")].iter().chain(place) {
                *text = text.replace(mac, here);
            }
        }
    }
    all
}

/// The text called `name`; the name itself when it does not exist, which a test looks for.
pub fn tr(name: &'static str) -> &'static str {
    CHOSEN.get(name).or_else(|| ENGLISH.get(name)).map_or(name, String::as_str)
}

/// A text with its `{holes}` filled in.
pub fn fill(name: &'static str, holes: &[(&str, &str)]) -> String {
    holes.iter().fold(tr(name).to_string(), |text, (hole, value)| text.replace(&format!("{{{hole}}}"), value))
}

/// "1 file", "3 files": the text called `name` holds both forms, split by a bar.
pub fn count(name: &'static str, n: usize) -> String {
    let (one, many) = tr(name).split_once('|').unwrap_or((tr(name), tr(name)));
    (if n == 1 { one } else { many }).replace("{n}", &n.to_string())
}

/// "Dec 24, 2026"
pub fn day(date: chrono::NaiveDate) -> String {
    use chrono::Datelike as _;
    let month = tr("date.months").split(' ').nth(date.month0() as usize).unwrap_or_default();
    fill("date.day", &[("month", month), ("day", &date.day().to_string()), ("year", &date.year().to_string())])
}

/// Every name in the English file, for the test that compares them with the code.
pub fn names() -> impl Iterator<Item = &'static str> {
    ENGLISH.keys().map(String::as_str)
}
