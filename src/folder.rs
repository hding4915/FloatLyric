//! LyricStore adapter: Local Lyrics as "artist - title.lrc" files in the Lyrics Folder.

use crate::core::{LyricStore, Track};
use crate::lrc::Lyrics;
use std::path::PathBuf;

pub struct LyricsFolder(pub PathBuf);

impl LyricsFolder {
    /// `%APPDATA%\FloatLyric\lyrics\`.
    pub fn default_location() -> Option<LyricsFolder> {
        Some(LyricsFolder(PathBuf::from(std::env::var_os("APPDATA")?).join("FloatLyric").join("lyrics")))
    }

    /// Where `track`'s Local Lyrics live.
    pub fn path(&self, track: &Track) -> PathBuf {
        // Characters Windows forbids in file names become '_'.
        let name: String = format!("{} - {}.lrc", track.artist, track.title)
            .chars()
            .map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c })
            .collect();
        self.0.join(name)
    }
}

impl LyricStore for LyricsFolder {
    fn load(&self, track: &Track) -> Option<Lyrics> {
        Lyrics::from_lrc(&std::fs::read_to_string(self.path(track)).ok()?)
    }

    fn save(&self, track: &Track, lyrics: &Lyrics) {
        let result = std::fs::create_dir_all(&self.0).and_then(|()| std::fs::write(self.path(track), lyrics.to_lrc()));
        if let Err(e) = result {
            eprintln!("Saving lyrics for {} failed: {e}", track.title);
        }
    }
}
