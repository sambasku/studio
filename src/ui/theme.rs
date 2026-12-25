//! Togok's dark theme (github.com/srctool/togok) without its blue: neutral greys, and the yellow of
//! style_tokens.json as the accent; the other colours only tell how far an episode is. Also the logos and the icon files.
use gpui::*;
use gpui_component::{Theme, ThemeMode};
use std::borrow::Cow;
use std::sync::Arc;

pub const BACK: u32 = 0x161616;
pub const SIDE: u32 = 0x1c1c1c;
/// under the pointer, buttons, the open tab
pub const RAISED: u32 = 0x232323;
/// the selected episode, a pressed button
pub const ACTIVE: u32 = 0x2b2b2b;
pub const LINE: u32 = 0x2e2e2e;
pub const TEXT: u32 = 0xf3f3f3;
pub const DIM: u32 = 0xa3a3a3;
pub const YELLOW: u32 = 0xffce28;
pub const INK: u32 = 0x1a1a1a;
pub const RED: u32 = 0xff7d70;
pub const GREEN: u32 = 0x6fce93;
pub const ORANGE: u32 = 0xff9f5a;
pub const PINK: u32 = 0xf08fb8;
pub const CLEAR: u32 = 0x00000000;

/// Commands, their output and commit hashes.
pub const CODE: &str = "Menlo";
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

    Theme::change(ThemeMode::Dark, None, cx);
    let t = Theme::global_mut(cx);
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
    t.scrollbar_thumb = c(LINE);
    t.scrollbar_thumb_hover = c(DIM);
    t.radius = px(6.);
    t.shadow = false;
}

macro_rules! icons {
    ($($name:literal),+) => {
        const ICONS: &[(&str, &[u8])] = &[$(($name, include_bytes!(concat!("../../assets/icons/", $name, ".svg")))),+];
    };
}
icons!(
    "alert", "bolt", "book", "branch", "calendar", "captions", "check", "clapper", "clock", "close", "commit",
    "copy", "down", "download", "film", "folder", "full", "gear", "hash", "home", "image", "layers", "left", "link",
    "list", "mic", "music", "paste", "pause", "pencil", "people", "phone", "play", "plus", "redo", "right",
    "scissors", "script", "search", "sent", "spark", "spin", "stop", "target", "terminal", "thought", "trash",
    "tray", "upload", "user", "wave", "web", "window", "words"
);

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS.iter().find(|(n, _)| *n == path).map(|(_, body)| Cow::Borrowed(*body)))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS.iter().map(|(n, _)| (*n).into()).collect())
    }
}
