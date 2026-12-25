//! A video played inside the window, with the page's own controls. GPUI cannot play video: on macOS the system does it,
//! elsewhere, and for files macOS does not know, ffmpeg gives the pictures one by one.
use super::widgets::*;
#[cfg(target_os = "macos")]
use super::video_mac::Layer;
use gpui::*;
use smallvec::smallvec;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use studio::stream::Stream;
use studio::text::tr;

/// Time between two looks at a video that is drawn picture by picture.
pub const PICTURE: Duration = Duration::from_millis(16);

/// Pictures that were shown. The graphics card still holds them until the window lets them go.
pub type Used = Rc<RefCell<Vec<Arc<RenderImage>>>>;

/// Dropping it stops the video and takes the picture away.
pub enum Video {
    #[cfg(target_os = "macos")]
    Layer(Layer),
    Pictures { stream: Stream, shown: RefCell<Option<Arc<RenderImage>>>, used: Used },
}

impl Video {
    /// Open a file and play it.
    pub fn open(path: &Path, used: &Used) -> Self {
        #[cfg(target_os = "macos")]
        if !studio::stream::forced()
            && !studio::episode::has_ext(path, &["webm", "mkv"])
            && let Some(layer) = Layer::open(path)
        {
            return Self::Layer(layer);
        }
        let stream = Stream::open(path, true);
        stream.play();
        Self::Pictures { stream, shown: RefCell::default(), used: used.clone() }
    }

    pub fn playing(&self) -> bool {
        match self {
            #[cfg(target_os = "macos")]
            Self::Layer(v) => v.playing(),
            Self::Pictures { stream, .. } => stream.playing(),
        }
    }

    /// The window has to be drawn again for every picture.
    pub fn needs_drawing(&self) -> bool {
        match self {
            #[cfg(target_os = "macos")]
            Self::Layer(_) => false,
            Self::Pictures { stream, .. } => stream.playing() || stream.waiting(),
        }
    }

    /// Where it is and how long it is, in seconds. The length is 0 until the file has been read.
    pub fn time(&self) -> (f64, f64) {
        match self {
            #[cfg(target_os = "macos")]
            Self::Layer(v) => v.time(),
            Self::Pictures { stream, .. } => stream.time(),
        }
    }

    pub fn toggle(&self) {
        match self {
            #[cfg(target_os = "macos")]
            Self::Layer(v) => v.toggle(),
            Self::Pictures { stream, .. } if stream.playing() => stream.pause(),
            Self::Pictures { stream, .. } => stream.play(),
        }
    }

    /// Jump to a part of the video, 0 to 1.
    pub fn seek(&self, part: f64) {
        match self {
            #[cfg(target_os = "macos")]
            Self::Layer(v) => v.seek(part),
            Self::Pictures { stream, .. } => {
                let on = stream.playing();
                stream.seek(part);
                if on {
                    stream.play();
                }
            }
        }
    }

    /// What fills the place of the video.
    pub fn picture(self: &Rc<Self>) -> AnyElement {
        match &**self {
            #[cfg(target_os = "macos")]
            Self::Layer(_) => {
                let v = self.clone();
                let put = move |b, window: &mut Window, _: &mut App| {
                    if let Self::Layer(l) = &*v {
                        l.place(b, window)
                    }
                };
                canvas(put, |_, _, _, _| {}).size_full().into_any_element()
            }
            Self::Pictures { stream, .. } if stream.broken() => {
                div().size_full().flex().items_center().justify_center().child(note(tr("video.cannot_play"))).into_any_element()
            }
            Self::Pictures { stream, shown, used } => {
                if let Some(f) = stream.picture()
                    && let Some(pixels) = image::RgbaImage::from_raw(f.width, f.height, f.pixels)
                {
                    let new = Arc::new(RenderImage::new(smallvec![image::Frame::new(pixels)]));
                    used.borrow_mut().extend(shown.replace(Some(new)));
                }
                let now = shown.borrow().clone();
                // not `img`: that one grows past its place when the place is wider than the picture
                let draw = move |b, _: (), window: &mut Window, _: &mut App| {
                    if let Some(p) = now {
                        let b = ObjectFit::Contain.get_bounds(b, p.size(0));
                        let _ = window.paint_image(b, Corners::default(), p, 0, false);
                    }
                };
                canvas(|_, _, _| (), draw).size_full().into_any_element()
            }
        }
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        #[allow(irrefutable_let_patterns)]
        if let Self::Pictures { shown, used, .. } = self {
            used.borrow_mut().extend(shown.take());
        }
    }
}
