//! Trusted `PATH`-only linker discovery.
//!
//! WOLFRS can select `rust-lld`, `mold`, or `wild`, but only from absolute
//! `PATH` entries. Relative entries (including `.`) are discarded before any
//! lookup, so a checked-out repository can never shadow a linker: an attacker
//! committing `./mold` gains nothing.
//!
//! Selection is declarative. `auto` only opts into `rust-lld`, which ships with
//! the toolchain; `mold` and `wild` are explicit opt-ins.

use std::path::{Component, Path, PathBuf};

/// Linker requested through configuration (`build.linker`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkerRequest {
    /// Use `rust-lld` when the platform toolchain provides it.
    #[default]
    Auto,
    /// Force `lld` when available.
    Lld,
    /// Force `mold` when available.
    Mold,
    /// Force `wild` when available.
    Wild,
    /// Never inject linker flags.
    System,
}

impl LinkerRequest {
    /// Parses the lowercase configuration spelling.
    pub fn parse(raw: &str) -> Result<Self, LinkerError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "lld" => Ok(Self::Lld),
            "mold" => Ok(Self::Mold),
            "wild" => Ok(Self::Wild),
            "system" | "" => Ok(Self::System),
            other => Err(LinkerError::Unknown(other.to_owned())),
        }
    }

    /// Returns the configuration spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Lld => "lld",
            Self::Mold => "mold",
            Self::Wild => "wild",
            Self::System => "system",
        }
    }
}

/// A linker that was actually found in a trusted directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkerChoice {
    /// `rust-lld` / `ld.lld`
    RustLld,
    /// `mold`
    Mold,
    /// `wild`
    Wild,
}

impl LinkerChoice {
    /// Returns the linker's canonical name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RustLld => "rust-lld",
            Self::Mold => "mold",
            Self::Wild => "wild",
        }
    }
}

/// An unrecognized `build.linker` value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LinkerError {
    /// The configured linker name is not supported.
    #[error("unknown linker `{0}`; expected `auto`, `lld`, `mold`, `wild`, or `system`")]
    Unknown(String),
}

/// Resolves `request` against trusted `PATH` directories.
#[must_use]
pub fn detect<I>(request: LinkerRequest, directories: I) -> Option<LinkerChoice>
where
    I: IntoIterator<Item = PathBuf>,
{
    let candidates: &[(&str, LinkerChoice)] = match request {
        LinkerRequest::System => return None,
        LinkerRequest::Auto | LinkerRequest::Lld => &[
            ("rust-lld", LinkerChoice::RustLld),
            ("ld.lld", LinkerChoice::RustLld),
            ("lld-link", LinkerChoice::RustLld),
        ],
        LinkerRequest::Mold => &[("mold", LinkerChoice::Mold)],
        LinkerRequest::Wild => &[("wild", LinkerChoice::Wild)],
    };
    let directories: Vec<PathBuf> = directories.into_iter().collect();
    for (name, choice) in candidates {
        if find_executable(name, directories.iter().cloned()).is_some() {
            return Some(*choice);
        }
    }
    None
}

/// Finds an executable named `name` inside a trusted `PATH` directory.
///
/// The returned path is absolute, so callers can execute it without consulting
/// the working directory. Relative and upward-stepping directories are never
/// searched.
#[must_use]
pub fn find_executable<I>(name: &str, directories: I) -> Option<PathBuf>
where
    I: IntoIterator<Item = PathBuf>,
{
    directories
        .into_iter()
        .filter(|directory| is_trusted_directory(directory))
        .map(|directory| directory.join(name))
        .find(|candidate| is_executable(candidate))
}

/// Returns the `PATH` directories, dropping entries WOLFRS refuses to search.
///
/// Empty entries (which POSIX shells interpret as the current directory) and
/// relative entries are removed.
#[must_use]
pub fn path_directories() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|value| {
            std::env::split_paths(&value)
                .filter(|directory| is_trusted_directory(directory))
                .collect()
        })
        .unwrap_or_default()
}

/// Returns whether a directory may be searched for a linker.
#[must_use]
pub fn is_trusted_directory(directory: &Path) -> bool {
    if directory.as_os_str().is_empty() || !directory.is_absolute() {
        return false;
    }
    // Absolute paths that step upwards could still escape into a checkout.
    !directory
        .components()
        .any(|component| matches!(component, Component::ParentDir))
}

/// Returns the `RUSTFLAGS` tokens that select `choice` for `target_os`.
///
/// MSVC targets take a linker path instead of a `-fuse-ld` argument.
#[must_use]
pub fn link_flags(choice: LinkerChoice, target_os: &str) -> Vec<String> {
    let windows = target_os.eq_ignore_ascii_case("windows");
    match choice {
        LinkerChoice::Mold if !windows => {
            vec!["-C".to_owned(), "link-arg=-fuse-ld=mold".to_owned()]
        }
        LinkerChoice::Wild if !windows => {
            vec!["-C".to_owned(), "link-arg=-fuse-ld=wild".to_owned()]
        }
        LinkerChoice::RustLld if windows => vec!["-C".to_owned(), "linker=rust-lld".to_owned()],
        LinkerChoice::RustLld => vec!["-C".to_owned(), "link-arg=-fuse-ld=lld".to_owned()],
        // Neither platform's linker family accepts these choices.
        LinkerChoice::Mold | LinkerChoice::Wild => Vec::new(),
    }
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_parse_their_configuration_spellings() {
        assert_eq!(LinkerRequest::parse("auto"), Ok(LinkerRequest::Auto));
        assert_eq!(LinkerRequest::parse("MOLD"), Ok(LinkerRequest::Mold));
        assert_eq!(LinkerRequest::parse("system"), Ok(LinkerRequest::System));
        assert!(LinkerRequest::parse("gnu-gold").is_err());
    }

    #[test]
    fn relative_path_entries_are_rejected() {
        let current = Path::new(".");
        assert!(!is_trusted_directory(current));
        assert!(!is_trusted_directory(Path::new("bin")));
        assert!(!is_trusted_directory(Path::new("")));
        assert!(!is_trusted_directory(Path::new("../shims")));
        let absolute = std::env::current_dir().expect("current directory");
        assert!(is_trusted_directory(&absolute));
    }

    #[cfg(unix)]
    fn make_executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        // Create the file first so metadata() succeeds on every platform.
        std::fs::write(path, b"fake linker").expect("write fake linker");
        let mut permissions = std::fs::metadata(path).expect("metadata").permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(path, permissions).expect("set permissions");
    }

    #[cfg(not(unix))]
    fn make_executable(path: &Path) {
        std::fs::write(path, b"fake linker").expect("write fake linker");
    }

    #[test]
    fn an_untrusted_current_directory_linker_is_never_selected() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mold = directory.path().join("mold");
        make_executable(&mold);
        // Searching `.` (the working directory) must not find it.
        let from_cwd = detect(LinkerRequest::Mold, vec![PathBuf::from(".")]);
        assert_eq!(from_cwd, None);
        // The same directory works once it is an absolute, trusted PATH entry.
        let trusted = detect(LinkerRequest::Mold, vec![directory.path().to_owned()]);
        assert_eq!(trusted, Some(LinkerChoice::Mold));
    }

    #[test]
    fn auto_only_accepts_lld() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mold = directory.path().join("mold");
        make_executable(&mold);
        assert_eq!(
            detect(LinkerRequest::Auto, vec![directory.path().to_owned()]),
            None
        );
        let lld = directory.path().join("rust-lld");
        make_executable(&lld);
        assert_eq!(
            detect(LinkerRequest::Auto, vec![directory.path().to_owned()]),
            Some(LinkerChoice::RustLld)
        );
    }

    #[test]
    fn system_request_never_injects_flags() {
        assert_eq!(detect(LinkerRequest::System, path_directories()), None);
    }

    #[test]
    fn link_flags_match_the_platform_family() {
        assert_eq!(
            link_flags(LinkerChoice::Mold, "linux"),
            vec!["-C".to_owned(), "link-arg=-fuse-ld=mold".to_owned()]
        );
        assert!(link_flags(LinkerChoice::Mold, "windows").is_empty());
        assert_eq!(
            link_flags(LinkerChoice::RustLld, "windows"),
            vec!["-C".to_owned(), "linker=rust-lld".to_owned()]
        );
        assert_eq!(
            link_flags(LinkerChoice::RustLld, "linux"),
            vec!["-C".to_owned(), "link-arg=-fuse-ld=lld".to_owned()]
        );
    }
}
