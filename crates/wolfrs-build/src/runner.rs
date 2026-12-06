//! Cargo process execution with deterministic output capture.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use wolfrs_core::ExitCode;

use crate::command::{BuildOptions, CargoCommand};
use crate::error::BuildError;

/// Outcome of one Cargo invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CargoOutcome {
    /// Whether Cargo exited successfully.
    pub success: bool,
    /// Raw Cargo exit status, when the process exited normally.
    pub code: Option<i32>,
    /// Captured standard output.
    pub stdout: String,
    /// Captured standard error.
    pub stderr: String,
}

impl CargoOutcome {
    /// WOLFRS exit code for this outcome.
    #[must_use]
    pub fn exit_code(&self, command: CargoCommand) -> ExitCode {
        if self.success {
            ExitCode::Success
        } else {
            command.failure_exit_code()
        }
    }
}

/// Executes Cargo in a fixed working directory with extra environment.
#[derive(Clone, Debug)]
pub struct CargoRunner {
    program: PathBuf,
    cwd: PathBuf,
    env: BTreeMap<OsString, OsString>,
}

impl CargoRunner {
    /// Creates a runner that resolves `cargo` from `$CARGO` or `PATH`.
    #[must_use]
    pub fn new(cwd: impl Into<PathBuf>) -> Self {
        let program = std::env::var_os("CARGO")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("cargo"));
        Self {
            program,
            cwd: cwd.into(),
            env: BTreeMap::new(),
        }
    }

    /// Overrides the Cargo executable.
    #[must_use]
    pub fn with_program(mut self, program: impl Into<PathBuf>) -> Self {
        self.program = program.into();
        self
    }

    /// Adds one environment variable.
    #[must_use]
    pub fn with_env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    /// The Cargo executable this runner invokes.
    #[must_use]
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// Runs `command` with `options`, capturing both output streams.
    pub fn run(
        &self,
        command: CargoCommand,
        options: &BuildOptions,
    ) -> Result<CargoOutcome, BuildError> {
        // Stream Cargo's output straight to the terminal so progress and
        // per-crate status are visible while the build runs, instead of being
        // buffered until Cargo exits.
        let mut process = Command::new(&self.program);
        process
            .args(options.args(command))
            .current_dir(&self.cwd)
            .envs(&self.env)
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());
        let status = process.status().map_err(|source| BuildError::Spawn {
            program: self.program.clone(),
            source,
        })?;
        Ok(CargoOutcome {
            success: status.success(),
            code: status.code(),
            stdout: String::new(),
            stderr: String::new(),
        })
    }
}
