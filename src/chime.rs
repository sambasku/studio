//! A short sound when long work is done, so nobody has to watch the screen.
use crate::episode::{Episode, Stage};
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chime {
    /// a video is finished
    Render,
    /// the script of a new episode or its voice is ready
    Narration,
    /// the script was changed
    Revision,
    /// long work ended without a result
    Failed,
}

impl Chime {
    pub fn play(self) {
        crate::stream::chime(match self {
            Self::Render => include_bytes!("../assets/sounds/render.wav"),
            Self::Narration => include_bytes!("../assets/sounds/narration.wav"),
            Self::Revision => include_bytes!("../assets/sounds/revision.wav"),
            Self::Failed => include_bytes!("../assets/sounds/failed.wav"),
        });
    }
}

type File = Option<(PathBuf, SystemTime)>;

/// What an agent can change in an episode, to tell afterwards what it did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    written: bool,
    script: String,
    voice: File,
    video: File,
}

impl Shape {
    pub fn of(ep: &Episode) -> Self {
        let read = |name: &str| fs::read_to_string(ep.dir.join(name)).unwrap_or_default();
        let voice = ep.audio.iter().find(|a| a.in_use);
        Self {
            written: ep.stage != Stage::Script,
            script: read("narasi.md") + &read("elevenlabs.txt"),
            voice: voice.map(|a| (a.file.path.clone(), a.file.modified)),
            video: ep.video.as_ref().map(|v| (v.path.clone(), v.modified)),
        }
    }

    /// The sound for what changed since `self`, the most important one; None when nothing of it did.
    pub fn until(&self, after: &Self) -> Option<Chime> {
        let new = |a: &File, b: &File| b.is_some() && a != b;
        if new(&self.video, &after.video) {
            Some(Chime::Render)
        } else if new(&self.voice, &after.voice) || (after.written && !self.written) {
            Some(Chime::Narration)
        } else {
            (after.written && after.script != self.script).then_some(Chime::Revision)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_result_has_its_own_sound() {
        let file = |n: &str| Some((PathBuf::from(n), SystemTime::UNIX_EPOCH));
        let empty = Shape::default();
        let written = Shape { written: true, script: "a".into(), ..Shape::default() };
        let changed = Shape { script: "b".into(), ..written.clone() };
        let voiced = Shape { voice: file("a.mp3"), ..changed.clone() };
        let filmed = Shape { video: file("a.mp4"), ..voiced.clone() };
        assert_eq!(empty.until(&written), Some(Chime::Narration));
        assert_eq!(written.until(&changed), Some(Chime::Revision));
        assert_eq!(changed.until(&voiced), Some(Chime::Narration));
        assert_eq!(voiced.until(&filmed), Some(Chime::Render));
        assert_eq!((filmed.until(&filmed), empty.until(&Shape { script: "x".into(), ..empty.clone() })), (None, None));
    }
}
