//! The macOS clipboard as assets. gpui reports files copied in Finder as plain text (their names), so the
//! pasteboard is read here directly: files first, then image data.
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeTIFF};
use objc2_foundation::{NSString, NSURL};
use std::path::PathBuf;

pub enum Clip {
    Files(Vec<PathBuf>),
    /// image data and its file extension
    Image(Vec<u8>, &'static str),
}

pub fn read() -> Option<Clip> {
    read_from(&NSPasteboard::generalPasteboard())
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::NSData;

    // a pasteboard of its own, so the user's clipboard is left alone
    fn board() -> objc2::rc::Retained<NSPasteboard> {
        let b = NSPasteboard::pasteboardWithUniqueName();
        b.clearContents();
        b
    }

    #[test]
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

    #[test]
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
