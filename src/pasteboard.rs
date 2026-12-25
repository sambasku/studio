//! The clipboard as assets: files first, then image data. gpui reports copied files as plain text, so the clipboard is
//! read here directly.
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeTIFF};
#[cfg(target_os = "macos")]
use objc2_foundation::{NSString, NSURL};
use std::path::PathBuf;

pub enum Clip {
    Files(Vec<PathBuf>),
    /// image data and its file extension
    Image(Vec<u8>, &'static str),
}

#[cfg(target_os = "macos")]
pub fn read() -> Option<Clip> {
    read_from(&NSPasteboard::generalPasteboard())
}

#[cfg(not(target_os = "macos"))]
pub fn read() -> Option<Clip> {
    let mut board = arboard::Clipboard::new().inspect_err(|e| log::warn!("clipboard: {e}")).ok()?;
    if let Ok(files) = board.get().file_list()
        && !files.is_empty()
    {
        return Some(Clip::Files(files));
    }
    let picture = board.get_image().ok()?;
    let mut png = std::io::Cursor::new(vec![]);
    let (width, height) = (picture.width as u32, picture.height as u32);
    image::write_buffer_with_format(&mut png, &picture.bytes, width, height, image::ColorType::Rgba8, image::ImageFormat::Png)
        .inspect_err(|e| log::warn!("image from the clipboard: {e}"))
        .ok()?;
    Some(Clip::Image(png.into_inner(), "png"))
}

#[cfg(target_os = "macos")]
fn read_from(board: &NSPasteboard) -> Option<Clip> {
    // SAFETY: AppKit's constant type names, valid for the whole life of the program
    let (file_url, png, tiff) = unsafe { (NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeTIFF) };
    let files: Vec<PathBuf> = board
        .pasteboardItems()
        .into_iter()
        .flat_map(|items| items.to_vec())
        .filter_map(|item| NSURL::URLWithString(&*item.stringForType(file_url)?))
        .filter_map(|url| url.filePathURL()?.path())
        .map(|p| PathBuf::from(p.to_string()))
        .collect();
    if !files.is_empty() {
        return Some(Clip::Files(files));
    }
    let (jpeg, heic) = (NSString::from_str("public.jpeg"), NSString::from_str("public.heic"));
    [(png, "png"), (&*jpeg, "jpg"), (&*heic, "heic"), (tiff, "tiff")].into_iter().find_map(|(kind, ext)| {
        let data = board.dataForType(kind)?.to_vec();
        (!data.is_empty()).then_some(Clip::Image(data, ext))
    })
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use objc2_foundation::NSData;

    // a pasteboard of its own, so the user's clipboard is left alone
    fn board() -> objc2::rc::Retained<NSPasteboard> {
        let b = NSPasteboard::pasteboardWithUniqueName();
        b.clearContents();
        b
    }

    // one test, because AppKit does not like two threads at its pasteboards at once
    #[test]
    fn files_then_pictures_and_never_text() {
        files_copied_in_finder();
        image_data_and_plain_text();
    }

    fn files_copied_in_finder() {
        let b = board();
        let url = NSURL::fileURLWithPath(&NSString::from_str("/tmp/Layar satu [1].png"));
        // SAFETY: AppKit's constant type name
        b.setString_forType(&url.absoluteString().unwrap(), unsafe { NSPasteboardTypeFileURL });
        match read_from(&b) {
            Some(Clip::Files(f)) => assert_eq!(f, [PathBuf::from("/tmp/Layar satu [1].png")]),
            _ => panic!("no file"),
        }
    }

    fn image_data_and_plain_text() {
        let b = board();
        // SAFETY: AppKit's constant type name
        b.setData_forType(Some(&NSData::with_bytes(b"png bytes")), unsafe { NSPasteboardTypePNG });
        assert!(matches!(read_from(&b), Some(Clip::Image(d, "png")) if d == b"png bytes"));
        b.clearContents();
        b.setString_forType(&NSString::from_str("halo"), &NSString::from_str("public.utf8-plain-text"));
        assert!(read_from(&b).is_none());
    }
}
