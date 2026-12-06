//! Cargo command selection and deterministic argument construction.

use std::ffi::OsString;
use std::path::PathBuf;

use wolfrs_core::ExitCode;

/// The Cargo subcommand WOLFRS delegates to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CargoCommand {
    /// `cargo build`
    Build,
    /// `cargo check`
    Check,
    /// `cargo run`
    Run,
    /// `cargo test`
    Test,
    /// `cargo bench`
    Bench,
    /// `cargo doc`
    Doc,
    /// `cargo clean`
    Clean,
    /// `cargo fix`
    Fix,
    /// `cargo package`
    Package,
}

impl CargoCommand {
    /// Stable subcommand spelling passed to `cargo`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Build => "build",
            Self::Check => "check",
            Self::Run => "run",
            Self::Test => "test",
            Self::Bench => "bench",
            Self::Doc => "doc",
            Self::Clean => "clean",
            Self::Fix => "fix",
            Self::Package => "package",
        }
    }

    /// Returns whether trailing user arguments are forwarded after `--`.
    #[must_use]
    pub const fn supports_passthrough(self) -> bool {
        matches!(self, Self::Run | Self::Test | Self::Bench | Self::Doc)
    }

    /// Exit code WOLFRS reports when this command fails.
    ///
    /// The project's documented contract is `0..=6`; compilation-shaped
    /// failures map to [`ExitCode::Build`] and test/run failures to
    /// [`ExitCode::General`] so scripts can distinguish them.
    #[must_use]
    pub const fn failure_exit_code(self) -> ExitCode {
        match self {
            Self::Run | Self::Test | Self::Bench => ExitCode::General,
            Self::Build | Self::Check | Self::Doc | Self::Clean | Self::Fix | Self::Package => {
                ExitCode::Build
            }
        }
    }
}

/// Options forwarded to the delegated Cargo invocation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildOptions {
    /// Build with optimizations (`--release`).
    pub release: bool,
    /// Explicit target triple.
    pub target: Option<String>,
    /// Packages selected with `--package`.
    pub packages: Vec<String>,
    /// Select every workspace member (`--workspace`).
    pub workspace: bool,
    /// Enabled features.
    pub features: Vec<String>,
    /// Enable every feature (`--all-features`).
    pub all_features: bool,
    /// Disable default features.
    pub no_default_features: bool,
    /// Compiler jobs (`--jobs`).
    pub jobs: Option<u32>,
    /// Permit VCS dirtiness for `fix`/`package` (`--allow-dirty`).
    pub allow_dirty: bool,
    /// Run without network access (`--offline`).
    pub offline: bool,
    /// Refuse lockfile changes (`--locked`).
    pub locked: bool,
    /// Extra Cargo configuration file (`--config <path>`).
    pub config: Option<PathBuf>,
    /// Arguments forwarded after `--`.
    pub passthrough: Vec<OsString>,
}

impl BuildOptions {
    /// Builds the complete argument vector for `command`.
    #[must_use]
    pub fn args(&self, command: CargoCommand) -> Vec<OsString> {
        let mut args = vec![OsString::from(command.as_str())];
        if self.release {
            args.push(OsString::from("--release"));
        }
        if let Some(target) = &self.target {
            args.push(OsString::from("--target"));
            args.push(OsString::from(target));
        }
        for package in &self.packages {
            args.push(OsString::from("--package"));
            args.push(OsString::from(package));
        }
        if self.workspace {
            args.push(OsString::from("--workspace"));
        }
        if !self.features.is_empty() {
            args.push(OsString::from("--features"));
            args.push(OsString::from(self.features.join(",")));
        }
        if self.all_features {
            args.push(OsString::from("--all-features"));
        }
        if self.no_default_features {
            args.push(OsString::from("--no-default-features"));
        }
        if let Some(jobs) = self.jobs {
            args.push(OsString::from("--jobs"));
            args.push(OsString::from(jobs.to_string()));
        }
        if self.allow_dirty && matches!(command, CargoCommand::Fix | CargoCommand::Package) {
            args.push(OsString::from("--allow-dirty"));
        }
        if self.offline {
            args.push(OsString::from("--offline"));
        }
        if self.locked {
            args.push(OsString::from("--locked"));
        }
        if let Some(config) = &self.config {
            args.push(OsString::from("--config"));
            args.push(config.as_os_str().to_os_string());
        }
        if command.supports_passthrough() && !self.passthrough.is_empty() {
            args.push(OsString::from("--"));
            args.extend(self.passthrough.iter().cloned());
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rendered(arguments: &[OsString]) -> Vec<String> {
        arguments
            .iter()
            .map(|value| value.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn every_flag_is_rendered_deterministically() {
        let options = BuildOptions {
            release: true,
            target: Some("aarch64-unknown-linux-gnu".to_owned()),
            packages: vec!["app".to_owned()],
            workspace: true,
            features: vec!["a".to_owned(), "b".to_owned()],
            all_features: true,
            no_default_features: true,
            jobs: Some(4),
            allow_dirty: false,
            offline: true,
            locked: true,
            config: Some(PathBuf::from("cfg.toml")),
            passthrough: Vec::new(),
        };
        let args = rendered(&options.args(CargoCommand::Build));
        assert_eq!(
            args,
            [
                "build",
                "--release",
                "--target",
                "aarch64-unknown-linux-gnu",
                "--package",
                "app",
                "--workspace",
                "--features",
                "a,b",
                "--all-features",
                "--no-default-features",
                "--jobs",
                "4",
                "--offline",
                "--locked",
                "--config",
                "cfg.toml",
            ]
        );
    }

    #[test]
    fn passthrough_is_only_forwarded_for_supporting_commands() {
        let options = BuildOptions {
            passthrough: vec![OsString::from("--nocapture")],
            ..BuildOptions::default()
        };
        assert_eq!(
            rendered(&options.args(CargoCommand::Test)),
            ["test", "--", "--nocapture"]
        );
        assert_eq!(rendered(&options.args(CargoCommand::Build)), ["build"]);
    }

    #[test]
    fn allow_dirty_is_limited_to_fix_and_package() {
        let options = BuildOptions {
            allow_dirty: true,
            ..BuildOptions::default()
        };
        assert_eq!(
            rendered(&options.args(CargoCommand::Package)),
            ["package", "--allow-dirty"]
        );
        assert_eq!(
            rendered(&options.args(CargoCommand::Fix)),
            ["fix", "--allow-dirty"]
        );
        assert_eq!(rendered(&options.args(CargoCommand::Build)), ["build"]);
    }

    #[test]
    fn failure_exit_codes_distinguish_compilation_from_tests() {
        assert_eq!(
            CargoCommand::Build.failure_exit_code().as_u8(),
            ExitCode::Build.as_u8()
        );
        assert_eq!(
            CargoCommand::Check.failure_exit_code().as_u8(),
            ExitCode::Build.as_u8()
        );
        assert_eq!(
            CargoCommand::Test.failure_exit_code().as_u8(),
            ExitCode::General.as_u8()
        );
        assert_eq!(
            CargoCommand::Run.failure_exit_code().as_u8(),
            ExitCode::General.as_u8()
        );
    }
}
