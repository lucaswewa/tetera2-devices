//! The managed mode's token file (tetera2's ADR-0004): a fresh random secret, in a file the
//! ready line names, readable only by the account the server runs as.
//!
//! Its folder is `%LOCALAPPDATA%\tetera2\tokens`, unless `--token-dir` names another. A file
//! there inherits the folder's permissions: in `%LOCALAPPDATA%`, the account's own, SYSTEM's
//! and the administrators'. The file is named for the server and its process, and removed when
//! the server stops.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// How many random bytes a token holds: 256 bits.
const TOKEN_BYTES: usize = 32;

/// The token folder under `%LOCALAPPDATA%`, from its value.
pub fn default_dir(local_app_data: Option<OsString>) -> Result<PathBuf, String> {
    match local_app_data {
        Some(folder) if !folder.is_empty() => {
            Ok(PathBuf::from(folder).join("tetera2").join("tokens"))
        }
        _ => {
            Err("%LOCALAPPDATA% isn't set, so there is no token folder: give `--token-dir`".into())
        }
    }
}

/// A fresh secret: random bytes from the operating system, in lower-case hex.
pub fn secret() -> Result<String, String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random bytes for the token: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A token file, removed when it is dropped.
#[derive(Debug)]
pub struct TokenFile {
    path: PathBuf,
}

impl TokenFile {
    /// Writes a fresh secret to `<dir>\<server>-<pid>.token`, making the folder if it is
    /// missing. A file left there by an earlier process with the same ID is replaced.
    pub fn create(dir: &Path, server: &str) -> Result<Self, String> {
        let at = |e: std::io::Error| format!("the token file, in {}: {e}", dir.display());
        std::fs::create_dir_all(dir).map_err(at)?;
        let name = format!("{server}-{}.token", std::process::id());
        let path = std::path::absolute(dir.join(name)).map_err(at)?;
        std::fs::write(&path, secret()?).map_err(at)?;
        Ok(Self { path })
    }

    /// The file's absolute path, as the ready line gives it.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TokenFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_under_local_app_data() {
        assert_eq!(
            default_dir(Some(r"C:\Users\me\AppData\Local".into())),
            Ok(PathBuf::from(r"C:\Users\me\AppData\Local\tetera2\tokens"))
        );
        assert!(default_dir(None).is_err());
        assert!(default_dir(Some("".into())).is_err());
    }

    #[test]
    fn secrets_are_fresh_hex() {
        let (a, b) = (secret().unwrap(), secret().unwrap());
        assert_eq!(a.len(), 2 * TOKEN_BYTES);
        assert!(
            a.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_ne!(a, b);
    }

    #[test]
    fn the_file_holds_the_secret_until_it_is_dropped() {
        let dir = std::env::temp_dir()
            .join(format!("tetera2-device-token-{}", std::process::id()))
            .join("made");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        let token = TokenFile::create(&dir, "tetera2-test").unwrap();
        let path = token.path().to_owned();
        assert!(path.is_absolute());
        assert_eq!(
            path.file_name().unwrap().to_string_lossy(),
            format!("tetera2-test-{}.token", std::process::id())
        );
        assert_eq!(
            std::fs::read_to_string(&path).unwrap().len(),
            2 * TOKEN_BYTES
        );
        drop(token);
        assert!(!path.exists());
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }
}
