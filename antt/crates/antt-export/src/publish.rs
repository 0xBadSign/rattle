// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! Putting the export at OUT, in the folder that OUT named when the command began. Between that and the
//! moment of writing stands the whole check, so the folder is remembered at the start ([`Folder::of`]),
//! and at the end it is taken hold of ([`Folder::enter`]) before anything in it is looked at or changed.
//! A folder that is by then another one is refused.
//!
//! On Unix the hold is the current directory: names in it are resolved from the folder itself, wherever
//! a path to it leads meanwhile. On Windows it is an open handle that does not share deletion, which keeps
//! the folder, and each above it, from being renamed or removed, on a path with no link in it.

use std::path::{Path, PathBuf};

/// The folder of OUT, as it was when the command began.
pub struct Folder {
    /// As OUT spells it (`.` if OUT is a bare name).
    spelled: PathBuf,
    /// What that led to.
    was: Identity,
}

/// A folder that is taken hold of: [`Held::at`] leads into it.
pub struct Held {
    base: PathBuf,
    #[cfg(windows)]
    _pin: std::fs::File,
}

impl Held {
    /// The path of `name` in the folder.
    fn at(&self, name: &str) -> PathBuf {
        self.base.join(name)
    }
}

/// The device and the number of the file in it.
#[cfg(unix)]
type Identity = (u64, u64);

/// The path with every link in it followed.
#[cfg(not(unix))]
type Identity = PathBuf;

#[cfg(unix)]
fn identity(path: &Path) -> std::io::Result<Identity> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).map(|it| (it.dev(), it.ino()))
}

#[cfg(not(unix))]
fn identity(path: &Path) -> std::io::Result<Identity> {
    std::fs::canonicalize(path)
}

const ANOTHER: &str = "its folder is not the one that it was when the command began";

impl Folder {
    /// The folder `spelled`, as it is now.
    pub fn of(spelled: &Path) -> std::io::Result<Folder> {
        Ok(Folder {
            spelled: spelled.to_path_buf(),
            was: identity(spelled)?,
        })
    }

    /// Take hold of the folder, if it is still the one. ON UNIX THIS CHANGES THE CURRENT DIRECTORY OF THE
    /// PROCESS: a relative path means something else afterwards.
    #[cfg(unix)]
    pub fn enter(&self) -> Result<Held, String> {
        std::env::set_current_dir(&self.spelled).map_err(|e| e.to_string())?;
        // (asked of where the process now is, not of the path again)
        match identity(Path::new(".")).map_err(|e| e.to_string())? == self.was {
            true => Ok(Held {
                base: PathBuf::new(),
            }),
            false => Err(ANOTHER.to_string()),
        }
    }

    /// Take hold of the folder, if it is still the one.
    #[cfg(windows)]
    pub fn enter(&self) -> Result<Held, String> {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        const FILE_SHARE_WRITE: u32 = 2;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let pin = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(&self.was)
            .map_err(|e| e.to_string())?;
        // (asked after the pin: OUT still leads there, and no part of the path has become a link)
        for path in [&self.spelled, &self.was] {
            if identity(path).map_err(|e| e.to_string())? != self.was {
                return Err(ANOTHER.to_string());
            }
        }
        Ok(Held {
            base: self.was.clone(),
            _pin: pin,
        })
    }

    /// Where there is no hold to take, the folder is only compared.
    #[cfg(not(any(unix, windows)))]
    pub fn enter(&self) -> Result<Held, String> {
        match identity(&self.spelled).map_err(|e| e.to_string())? == self.was {
            true => Ok(Held {
                base: self.was.clone(),
            }),
            false => Err(ANOTHER.to_string()),
        }
    }
}

/// Write `bytes` to `name` in the held folder, whole or not at all: to `name.partial`, which is then
/// moved onto `name`. `out` is OUT as it was given, for the messages. (What bears either name is this
/// command's own, or nothing: [`crate::in_the_way`]. An older `name.partial` is removed and the file
/// made anew)
pub fn put(held: &Held, name: &str, out: &str, bytes: &[u8]) -> Result<(), String> {
    let beside = crate::partial(out);
    let (at, at_beside) = (held.at(name), held.at(&crate::partial(name)));
    // (looked at again: the check may have taken a while, and something may stand there now)
    let there = [(&at, out), (&at_beside, beside.as_str())];
    if let Some(why) = (there.iter()).find_map(|(at, w)| crate::in_the_way(at, w, out)) {
        return Err(why);
    }
    match std::fs::remove_file(&at_beside) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            let why = format!("the export is written to {beside}, then moved onto {out}");
            return Err(format!("{why}; {beside} cannot be cleared for it: {e}"));
        }
        _ => {}
    }
    let anew = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&at_beside);
    if let Err(e) = anew.and_then(|mut f| std::io::Write::write_all(&mut f, bytes)) {
        // (what someone else has just made there is not this command's to remove)
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            let _ = std::fs::remove_file(&at_beside);
        }
        return Err(format!(
            "{beside}, which would then be moved onto {out}: {e}"
        ));
    }
    std::fs::rename(&at_beside, &at).map_err(|e| {
        let _ = std::fs::remove_file(&at_beside);
        format!("{out}: {e}")
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// Once the folder is held, what is put lands in it, though the path to it then leads elsewhere.
    ///
    /// This fails if [`put`] resolves the path of OUT again. (The one test here that changes the current
    /// directory: it gives only whole paths to everything else.)
    #[test]
    fn a_held_folder_is_written_to_wherever_its_path_leads() {
        let dir = std::env::temp_dir().join(format!("antt-export-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let [out_dir, moved, other] = ["out-dir", "moved", "other"].map(|it| dir.join(it));
        std::fs::create_dir_all(&out_dir).expect("made");
        std::fs::create_dir_all(&other).expect("made");
        std::fs::write(other.join("out.partial"), "not to be touched").expect("written");
        let before = std::env::current_dir().expect("a current directory");
        let held = Folder::of(&out_dir).expect("there").enter().expect("held");
        std::fs::rename(&out_dir, &moved).expect("moved");
        std::os::unix::fs::symlink(&other, &out_dir).expect("a link");
        let out = out_dir.join("out");
        let put = put(&held, "out", out.to_str().expect("UTF-8"), b"bytes");
        std::env::set_current_dir(before).expect("back");
        put.expect("written");
        assert_eq!(std::fs::read(moved.join("out")).expect("there"), b"bytes");
        assert!(!other.join("out").exists());
        let kept = std::fs::read_to_string(other.join("out.partial")).expect("there");
        assert_eq!(kept, "not to be touched");
        std::fs::remove_dir_all(dir).expect("removable");
    }
}
