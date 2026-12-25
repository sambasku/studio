//! Togok's dark theme (github.com/srctool/togok) without its blue: neutral greys, and the yellow of
//! style_tokens.json as the accent; the other colours only tell how far an episode is. Also the logos and the icon files.
use gpui::*;
use gpui_component::scroll::ScrollbarShow;
use gpui_component::{Theme, ThemeMode};
use std::borrow::Cow;
use std::sync::{Arc, OnceLock};

pub const BACK: u32 = 0x161616;
pub const SIDE: u32 = 0x1c1c1c;
/// under the pointer, buttons, the open tab
pub const RAISED: u32 = 0x232323;
/// the selected episode, a pressed button
pub const ACTIVE: u32 = 0x2b2b2b;
pub const LINE: u32 = 0x2e2e2e;
/// how far something is scrolled
pub const MARK: u32 = 0x565656;
pub const TEXT: u32 = 0xf3f3f3;
pub const DIM: u32 = 0xa3a3a3;
pub const YELLOW: u32 = 0xffce28;
pub const INK: u32 = 0x1a1a1a;
pub const RED: u32 = 0xff7d70;
pub const GREEN: u32 = 0x6fce93;
pub const ORANGE: u32 = 0xff9f5a;
pub const PINK: u32 = 0xf08fb8;
pub const CLEAR: u32 = 0x00000000;

/// The letters of the window, and those of commands, their output and commit hashes.
static FONTS: OnceLock<(SharedString, SharedString)> = OnceLock::new();

pub fn letters() -> SharedString {
    FONTS.get().map_or(".SystemUIFont".into(), |f| f.0.clone())
}
pub fn code() -> SharedString {
    FONTS.get().map_or("Menlo".into(), |f| f.1.clone())
}

/// The first of these fonts this computer has; Linux has no fixed one for its windows.
fn choose_fonts(cx: &App) -> (SharedString, SharedString) {
    if cfg!(target_os = "macos") {
        return (".SystemUIFont".into(), "Menlo".into());
    }
    let have = cx.text_system().all_font_names();
    let first = |names: &[&'static str], or: &'static str| {
        SharedString::from(names.iter().find(|n| have.iter().any(|h| h == *n)).copied().unwrap_or(or))
    };
    let code = ["Cascadia Mono", "Consolas", "JetBrains Mono", "Ubuntu Mono", "Ubuntu Sans Mono", "Noto Sans Mono", "DejaVu Sans Mono", "Liberation Mono"];
    let text = ["Inter", "Adwaita Sans", "Ubuntu Sans", "Ubuntu", "Cantarell", "Noto Sans", "Open Sans", "DejaVu Sans", "Liberation Sans"];
    let windows = cfg!(target_os = "windows");
    (if windows { ".SystemUIFont".into() } else { first(&text, TITLE) }, first(&code, if windows { "Consolas" } else { "monospace" }))
}
/// Poppins, close to the lettering of the logo, for the word "Studio" next to it.
pub const TITLE: &str = "Poppins";

/// The white SambasKu logos, at twice the size they are shown.
pub fn logo_horizontal() -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../../assets/logo_horizontal.png").to_vec()))
}
pub fn logo_portrait() -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../../assets/logo_portrait.png").to_vec()))
}

pub fn setup(cx: &mut App) {
    let poppins = Cow::Borrowed(include_bytes!("../../assets/fonts/Poppins-Medium.ttf").as_slice());
    cx.text_system().add_fonts(vec![poppins]).expect("Poppins from assets/fonts");

    let _ = FONTS.set(choose_fonts(cx));

    Theme::change(ThemeMode::Dark, None, cx);
    let t = Theme::global_mut(cx);
    (t.font_family, t.mono_font_family) = (letters(), code());
    let c = |v: u32| Hsla::from(rgb(v));
    t.background = c(SIDE);
    t.foreground = c(TEXT);
    t.muted = c(RAISED);
    t.muted_foreground = c(DIM);
    t.border = c(LINE);
    t.input = c(LINE);
    t.ring = c(YELLOW);
    t.caret = c(YELLOW);
    t.selection = Hsla::from(rgba(0xffce2840));
    t.popover = c(SIDE);
    t.popover_foreground = c(TEXT);
    t.scrollbar = Hsla::from(rgba(CLEAR));
    t.scrollbar_thumb = c(MARK);
    t.scrollbar_show = ScrollbarShow::Always;
    t.scrollbar_thumb_hover = c(DIM);
    t.radius = px(6.);
    t.shadow = false;
    // the bar with the buttons of the window, on Windows and Linux
    t.title_bar = c(SIDE);
    t.title_bar_border = c(LINE);
    t.secondary_hover = c(ACTIVE);
    t.secondary_active = c(LINE);
    t.secondary_foreground = c(TEXT);
}

macro_rules! icons {
    ($($name:literal),+) => {
        const ICONS: &[(&str, &[u8])] = &[$(($name, include_bytes!(concat!("../../assets/icons/", $name, ".svg")))),+];
    };
}
icons!(
    "alert", "archive", "bolt", "book", "branch", "calendar", "captions", "check", "clapper", "clock", "close", "cog", "commit",
    "copy", "down", "download", "film", "folder", "full", "hash", "home", "image", "layers", "left", "link",
    "list", "mail", "mic", "music", "paste", "pause", "pencil", "people", "phone", "play", "plus", "redo", "right",
    "scissors", "script", "search", "sent", "spark", "speaker", "spin", "stop", "target", "terminal", "thought", "trash",
    "tray", "upload", "user", "wave", "web", "window", "window-close", "window-maximize", "window-minimize", "window-restore",
    "words"
);

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        // the controls of gpui-component ask for theirs by path
        let path = path.trim_start_matches("icons/").trim_end_matches(".svg");
        Ok(ICONS.iter().find(|(n, _)| *n == path).map(|(_, body)| Cow::Borrowed(*body)))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS.iter().map(|(n, _)| (*n).into()).collect())
    }
}
