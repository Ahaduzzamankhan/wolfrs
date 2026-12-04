//! `clap` command tree for `wolfrs`.

use std::ffi::OsString;
use std::path::PathBuf;

use clap::{ArgAction, Args, Parser, Subcommand, ValueEnum};
use wolfrs_diagnostics::MessageFormat;

use crate::version::VERSION;

/// Top-level `wolfrs` invocation.
#[derive(Debug, Parser)]
#[command(
    name = "wolfrs",
    bin_name = "wolfrs",
    version = VERSION,
    about = "Security-first, Cargo-compatible Rust package manager and developer toolchain",
    long_about = "WOLFRS is a security-first, Cargo-compatible Rust package manager, adaptive build \
                  orchestrator, and unified developer toolchain. Commands that ship in later roadmap \
                  phases parse cleanly and return a structured `NotImplemented` error.",
    arg_required_else_help = true,
    subcommand_required = true,
    propagate_version = true
)]
pub struct Cli {
    /// Flags shared by every command.
    #[command(flatten)]
    pub global: GlobalArgs,
    /// Command to execute.
    #[command(subcommand)]
    pub command: Command,
}

/// Flags accepted before or after every subcommand.
#[derive(Debug, Args)]
pub struct GlobalArgs {
    /// Increase diagnostic verbosity (repeatable).
    #[arg(short, long, action = ArgAction::Count, global = true, conflicts_with = "quiet")]
    pub verbose: u8,

    /// Suppress non-error diagnostics.
    #[arg(short, long, global = true)]
    pub quiet: bool,

    /// Control ANSI styling.
    #[arg(long, value_enum, default_value_t = ColorMode::Auto, global = true)]
    pub color: ColorMode,

    /// Select human-readable or NDJSON diagnostics.
    #[arg(long, value_enum, default_value_t = MessageFormatArg::Human, global = true)]
    pub message_format: MessageFormatArg,

    /// Path to an explicit `Cargo.toml`.
    #[arg(long, value_name = "PATH", global = true)]
    pub manifest_path: Option<PathBuf>,

    /// Refuse to change the lockfile.
    #[arg(long, global = true)]
    pub locked: bool,

    /// Equivalent to `--locked --offline`.
    #[arg(long, global = true)]
    pub frozen: bool,

    /// Disable all network access.
    #[arg(long, global = true)]
    pub offline: bool,

    /// Highest-precedence inline configuration override (`KEY=VALUE`).
    #[arg(long, value_name = "KEY=VALUE", action = ArgAction::Append, global = true)]
    pub config: Vec<String>,

    /// Override the `WolfPilot` scheduling profile.
    #[arg(long, value_enum, value_name = "PROFILE", global = true)]
    pub profile_resource: Option<ResourceProfile>,

    /// Override the security trust policy.
    #[arg(long, value_enum, value_name = "POLICY", global = true)]
    pub trust_policy: Option<TrustPolicyArg>,

    /// Enable non-interactive CI behavior.
    #[arg(long, global = true)]
    pub ci: bool,
}

/// ANSI styling policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum ColorMode {
    /// Enable color only when stderr is a terminal and `NO_COLOR` is unset.
    #[default]
    Auto,
    /// Always emit ANSI styling.
    Always,
    /// Never emit ANSI styling.
    Never,
}

/// Diagnostic output format accepted on the command line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum MessageFormatArg {
    /// Human-readable terminal output.
    #[default]
    Human,
    /// NDJSON event stream.
    Json,
}

impl From<MessageFormatArg> for MessageFormat {
    fn from(value: MessageFormatArg) -> Self {
        match value {
            MessageFormatArg::Human => Self::Human,
            MessageFormatArg::Json => Self::Json,
        }
    }
}

/// `WolfPilot` resource profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ResourceProfile {
    /// Maximize throughput when memory headroom is available.
    Fast,
    /// Balance throughput against memory pressure.
    Balanced,
    /// Minimize peak memory and compiler concurrency.
    LowResource,
}

/// Security trust policy selected for this invocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum TrustPolicyArg {
    /// Warn about compile-time code execution.
    Default,
    /// Permit vetted compile-time code execution.
    Trusted,
    /// Block unapproved compile-time code execution.
    Strict,
    /// Evaluate a project-provided capability policy.
    Custom,
}

/// Placeholder positional arguments parsed for forward compatibility.
#[derive(Debug, Default, Args)]
pub struct StubArgs {
    /// Arguments reserved for this command's later implementation.
    #[arg(value_name = "ARGS")]
    pub args: Vec<String>,
}

/// Arguments after `--` forwarded to an underlying tool or test binary.
#[derive(Debug, Default, Args)]
pub struct PassThroughArgs {
    /// Arguments forwarded verbatim after `--`.
    #[arg(last = true, value_name = "ARGS", allow_hyphen_values = true)]
    pub args: Vec<OsString>,
}

/// All planned top-level commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create a package in an existing directory.
    Init(StubArgs),
    /// Create a new package directory.
    New(StubArgs),
    /// Add dependencies to the manifest.
    Add(StubArgs),
    /// Remove dependencies from the manifest.
    Remove(StubArgs),
    /// Hydrate a project or install a binary.
    Install(StubArgs),
    /// Uninstall a binary.
    Uninstall(StubArgs),
    /// Update dependency versions.
    Update(StubArgs),
    /// Compile the current package.
    Build(StubArgs),
    /// Check the current package without producing code.
    Check(StubArgs),
    /// Run the current package.
    Run(PassThroughArgs),
    /// Run tests.
    Test(PassThroughArgs),
    /// Run benchmarks.
    Bench(PassThroughArgs),
    /// Remove build artifacts.
    Clean(StubArgs),
    /// Apply compiler suggestions.
    Fix(StubArgs),
    /// Format source code.
    Fmt(PassThroughArgs),
    /// Run Clippy lints.
    Clippy(PassThroughArgs),
    /// Build documentation.
    Doc(StubArgs),
    /// Display the dependency tree.
    Tree(StubArgs),
    /// Search a registry.
    Search(StubArgs),
    /// Show package information.
    Info(StubArgs),
    /// Publish a package.
    Publish(StubArgs),
    /// Create a distributable package archive.
    Package(StubArgs),
    /// Audit dependencies and licenses.
    Audit(StubArgs),
    /// Emit machine-readable workspace metadata.
    Metadata(StubArgs),
    /// Inspect or override configuration.
    Config(StubArgs),
    /// Inspect or maintain the package and artifact caches.
    Cache(StubArgs),
    /// Analyze build bottlenecks and resource usage.
    Analyze(StubArgs),
    /// Diagnose the local toolchain and environment.
    Doctor(StubArgs),
    /// Manage the WOLFRS installation.
    #[command(name = "self")]
    SelfCommand(SelfArgs),
}

impl Command {
    /// Returns the canonical invocation label used in diagnostics.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Init(_) => "wolfrs init",
            Self::New(_) => "wolfrs new",
            Self::Add(_) => "wolfrs add",
            Self::Remove(_) => "wolfrs remove",
            Self::Install(_) => "wolfrs install",
            Self::Uninstall(_) => "wolfrs uninstall",
            Self::Update(_) => "wolfrs update",
            Self::Build(_) => "wolfrs build",
            Self::Check(_) => "wolfrs check",
            Self::Run(_) => "wolfrs run",
            Self::Test(_) => "wolfrs test",
            Self::Bench(_) => "wolfrs bench",
            Self::Clean(_) => "wolfrs clean",
            Self::Fix(_) => "wolfrs fix",
            Self::Fmt(_) => "wolfrs fmt",
            Self::Clippy(_) => "wolfrs clippy",
            Self::Doc(_) => "wolfrs doc",
            Self::Tree(_) => "wolfrs tree",
            Self::Search(_) => "wolfrs search",
            Self::Info(_) => "wolfrs info",
            Self::Publish(_) => "wolfrs publish",
            Self::Package(_) => "wolfrs package",
            Self::Audit(_) => "wolfrs audit",
            Self::Metadata(_) => "wolfrs metadata",
            Self::Config(_) => "wolfrs config",
            Self::Cache(_) => "wolfrs cache",
            Self::Analyze(_) => "wolfrs analyze",
            Self::Doctor(_) => "wolfrs doctor",
            Self::SelfCommand(command) => command.command.label(),
        }
    }
}

/// Arguments for `wolfrs self`.
#[derive(Debug, Args)]
pub struct SelfArgs {
    /// Installation action to perform.
    #[command(subcommand)]
    pub command: SelfCommand,
}

/// Subcommands of `wolfrs self`.
#[derive(Debug, Subcommand)]
pub enum SelfCommand {
    /// Update the `wolfrs` executable.
    Update(StubArgs),
    /// Install the optional `wolf` alias.
    #[command(name = "install-alias")]
    InstallAlias(StubArgs),
}

impl SelfCommand {
    fn label(&self) -> &'static str {
        match self {
            Self::Update(_) => "wolfrs self update",
            Self::InstallAlias(_) => "wolfrs self install-alias",
        }
    }
}
