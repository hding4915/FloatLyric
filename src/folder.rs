//! LyricStore adapter: Local Lyrics as "artist - title.lrc" files in the Lyrics Folder.

use crate::core::{LyricStore, Track};
use crate::lrc::Lyrics;
use std::path::{Path, PathBuf};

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

    /// `track`'s lyrics file, created empty (with the folder) when missing; an existing one is left as is.
    pub fn create_if_missing(&self, track: &Track) -> std::io::Result<PathBuf> {
        let path = self.path(track);
        std::fs::create_dir_all(&self.0)?;
        match std::fs::File::create_new(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => Err(e),
            _ => Ok(path),
        }
    }

    fn lyric_files(&self) -> impl Iterator<Item = PathBuf> {
        std::fs::read_dir(&self.0)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lrc")))
    }

    pub fn has_lyrics(&self) -> bool {
        self.lyric_files().next().is_some()
    }

    /// Moves every `.lrc` file into `to`. A file whose name already exists in `to` is never
    /// overwritten: it's skipped and stays here, as does any file that fails to move.
    pub fn move_to(&self, to: &Path) -> Moved {
        let mut result = Moved::default();
        if let Err(e) = std::fs::create_dir_all(to) {
            eprintln!("{}: {e}", to.display());
        }
        for from in self.lyric_files() {
            let target = to.join(from.file_name().unwrap());
            // rename fails across drives; copy, then delete only once the copy is complete.
            let ok = !target.exists()
                && (std::fs::rename(&from, &target).is_ok()
                    || (std::fs::copy(&from, &target).is_ok() && std::fs::remove_file(&from).is_ok()));
            if ok { result.moved += 1 } else { result.skipped += 1 }
        }
        result
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Moved {
    pub moved: usize,
    pub skipped: usize,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("floatlyric-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn move_skips_same_named_files_and_leaves_them_in_the_old_folder() {
        let (old, new) = (LyricsFolder(temp_dir("old")), temp_dir("new").join("nested"));
        assert!(!old.has_lyrics(), "a missing folder holds no lyrics");
        fs::create_dir_all(&old.0).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(old.0.join("A - One.lrc"), "old one").unwrap();
        fs::write(old.0.join("B - Two.lrc"), "old two").unwrap();
        fs::write(old.0.join("notes.txt"), "not lyrics").unwrap();
        fs::write(new.join("B - Two.lrc"), "new two").unwrap();
        assert!(old.has_lyrics());

        assert_eq!(old.move_to(&new), Moved { moved: 1, skipped: 1 });

        assert_eq!(fs::read_to_string(new.join("A - One.lrc")).unwrap(), "old one");
        assert!(!old.0.join("A - One.lrc").exists());
        assert_eq!(fs::read_to_string(new.join("B - Two.lrc")).unwrap(), "new two", "never overwritten");
        assert_eq!(fs::read_to_string(old.0.join("B - Two.lrc")).unwrap(), "old two", "skipped file stays");
        assert!(old.0.join("notes.txt").exists(), "only lyrics move");
        let _ = fs::remove_dir_all(&old.0);
        let _ = fs::remove_dir_all(new.parent().unwrap());
    }

    #[test]
    fn create_if_missing_makes_an_empty_file_and_never_touches_an_existing_one() {
        let folder = LyricsFolder(temp_dir("create").join("nested"));
        let track = Track { title: "What?".into(), artist: "A".into(), duration_ms: 0 };

        let path = folder.create_if_missing(&track).unwrap();
        assert_eq!(path, folder.path(&track));
        assert_eq!(fs::read_to_string(&path).unwrap(), "", "a missing folder is created too");
        assert_eq!(folder.load(&track), None, "an empty file is no lyrics yet");

        fs::write(&path, "[00:01.00]kept").unwrap();
        folder.create_if_missing(&track).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "[00:01.00]kept");
        let _ = fs::remove_dir_all(folder.0.parent().unwrap());
    }
}
