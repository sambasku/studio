//! A video played inside the window. GPUI cannot play video, but its window is drawn by an ordinary Core Animation
//! layer: macOS puts the video in a layer above it, on the place the page keeps free. The controls are the page's own.
use gpui::{Bounds, Pixels, Window};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use objc2_av_foundation::{AVPlayer, AVPlayerLayer};
use objc2_core_media::CMTime;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL};
use objc2_quartz_core::CATransaction;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::Cell;
use std::path::Path;

/// Dropping it stops the video and takes the picture away.
pub struct Video {
    player: Retained<AVPlayer>,
    layer: Retained<AVPlayerLayer>,
    placed: Cell<Option<NSRect>>,
}

impl Video {
    /// Open a file and play it.
    pub fn open(path: &Path) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
        // SAFETY: plain AVFoundation calls on the main thread
        let (player, layer) = unsafe {
            let player = AVPlayer::playerWithURL(&url, main);
            let layer = AVPlayerLayer::playerLayerWithPlayer(Some(&player));
            player.play();
            (player, layer)
        };
        Some(Self { player, layer, placed: Cell::new(None) })
    }

    pub fn playing(&self) -> bool {
        // SAFETY: as in `open`
        unsafe { self.player.rate() != 0. }
    }

    /// Where it is and how long it is, in seconds. The length is 0 until the file has been read.
    pub fn time(&self) -> (f64, f64) {
        // SAFETY: as in `open`
        let (now, length) = unsafe {
            (self.player.currentTime().seconds(), self.player.currentItem().map_or(0., |i| i.duration().seconds()))
        };
        let length = if length.is_finite() { length } else { 0. };
        (now.clamp(0., length), length)
    }

    pub fn toggle(&self) {
        let (now, length) = self.time();
        if !self.playing() && length > 0. && now > length - 0.1 {
            self.seek(0.);
        }
        // SAFETY: as in `open`
        unsafe {
            if self.playing() { self.player.pause() } else { self.player.play() }
        }
    }

    /// Jump to a part of the video, 0 to 1.
    pub fn seek(&self, part: f64) {
        let to = self.time().1 * part.clamp(0., 1.);
        // SAFETY: as in `open`; the exact moment, not the nearest key frame
        unsafe {
            let (at, exact) = (CMTime::with_seconds(to, 600), CMTime::with_seconds(0., 600));
            self.player.seekToTime_toleranceBefore_toleranceAfter(at, exact, exact);
        }
    }

    /// Put the picture where the page drew its place. Called on every frame, so it only acts on a change.
    pub fn place(&self, bounds: Bounds<Pixels>, window: &Window) {
        let Ok(RawWindowHandle::AppKit(handle)) = HasWindowHandle::window_handle(window).map(|h| h.as_raw()) else { return };
        // SAFETY: GPUI hands out its live view, and drawing happens on the main thread
        let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
        let Some(page) = view.layer() else { return };
        let n = |p: Pixels| f64::from(f32::from(p));
        // AppKit counts from the bottom
        let y = if view.isFlipped() { n(bounds.origin.y) } else { view.bounds().size.height - n(bounds.bottom()) };
        let size = NSSize::new(n(bounds.size.width), n(bounds.size.height));
        let to = NSRect::new(NSPoint::new(n(bounds.origin.x), y), size);
        if self.placed.get() == Some(to) {
            return;
        }
        // without this every change of place would slide
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.layer.setFrame(to);
        if self.placed.replace(Some(to)).is_none() {
            page.addSublayer(&self.layer);
        }
        CATransaction::commit();
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        // SAFETY: as in `open`
        unsafe { self.player.pause() }
        self.layer.removeFromSuperlayer();
    }
}
