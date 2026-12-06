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

/// Rust edition accepted by project scaffolding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum EditionArg {
    /// Rust 2021 edition.
    #[value(name = "2021")]
    E2021,
    /// Rust 2024 edition.
    #[default]
    #[value(name = "2024")]
    E2024,
}

impl From<EditionArg> for wolfrs_manifest::Edition {
    fn from(value: EditionArg) -> Self {
        match value {
            EditionArg::E2021 => Self::E2021,
            EditionArg::E2024 => Self::E2024,
        }
    }
}

/// Version-control policy accepted by project scaffolding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum VcsArg {
    /// Initialize a Git repository.
    #[default]
    Git,
    /// Skip version control.
    None,
}

impl From<VcsArg> for wolfrs_manifest::Vcs {
    fn from(value: VcsArg) -> Self {
        match value {
            VcsArg::Git => Self::Git,
            VcsArg::None => Self::None,
        }
    }
}

/// Options shared by `wolfrs init` and `wolfrs new`.
#[derive(Debug, Args)]
pub struct ScaffoldArgs {
    /// Generate a binary package (the default).
    #[arg(long, conflicts_with = "lib")]
    pub bin: bool,

    /// Generate a library package.
    #[arg(long)]
    pub lib: bool,

    /// Override the package name inferred from the directory.
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,

    /// Rust edition written to the generated manifest.
    #[arg(long, value_enum, default_value_t = EditionArg::E2024)]
    pub edition: EditionArg,

    /// Version-control initialization policy.
    #[arg(long, value_enum, default_value_t = VcsArg::Git)]
    pub vcs: VcsArg,
}

impl ScaffoldArgs {
    /// Returns the selected package kind, defaulting to a binary target.
    #[must_use]
    pub fn kind(&self) -> wolfrs_manifest::PackageKind {
        if self.lib {
            wolfrs_manifest::PackageKind::Lib
        } else {
            wolfrs_manifest::PackageKind::Bin
        }
    }

    /// Converts CLI arguments into library scaffolding options.
    #[must_use]
    pub fn options(&self) -> wolfrs_manifest::ScaffoldOptions {
        let mut options = wolfrs_manifest::ScaffoldOptions::new()
            .with_kind(self.kind())
            .with_edition(self.edition.into())
            .with_vcs(self.vcs.into());
        if let Some(name) = &self.name {
            options = options.with_name(name.clone());
        }
        options
    }
}

/// Arguments for `wolfrs init`.
#[derive(Debug, Args)]
pub struct InitArgs {
    /// Directory to initialize (defaults to the current directory).
    #[arg(value_name = "PATH", default_value = ".")]
    pub path: PathBuf,
    /// Scaffolding options.
    #[command(flatten)]
    pub scaffold: ScaffoldArgs,
}

impl InitArgs {
    /// Returns library scaffolding options, omitting an inferred name when unset.
    #[must_use]
    pub fn options(&self) -> wolfrs_manifest::ScaffoldOptions {
        self.scaffold.options()
    }
}

/// Arguments for `wolfrs new`.
#[derive(Debug, Args)]
pub struct NewArgs {
    /// New package directory.
    #[arg(value_name = "PATH")]
    pub path: PathBuf,
    /// Scaffolding options.
    #[command(flatten)]
    pub scaffold: ScaffoldArgs,
}

impl NewArgs {
    /// Returns library scaffolding options, omitting an inferred name when unset.
    #[must_use]
    pub fn options(&self) -> wolfrs_manifest::ScaffoldOptions {
        self.scaffold.options()
    }
}

/// Output format for configuration data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum ConfigFormat {
    /// TOML assignments.
    #[default]
    Toml,
    /// JSON objects.
    Json,
}

/// Arguments for `wolfrs config`.
#[derive(Debug, Args)]
pub struct ConfigArgs {
    /// Format used by `get` and `list`.
    #[arg(long, value_enum, default_value_t = ConfigFormat::Toml, global = true)]
    pub format: ConfigFormat,

    /// Annotate values with the layer that supplied them.
    #[arg(long, global = true)]
    pub show_origin: bool,

    /// Print credential values instead of `[REDACTED]`.
    #[arg(long, global = true)]
    pub show_secrets: bool,

    /// Configuration action.
    #[command(subcommand)]
    pub command: ConfigCommand,
}

/// Configuration subcommands.
#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Print one effective configuration value.
    Get(ConfigGetArgs),
    /// Print every effective configuration value.
    List(ConfigListArgs),
    /// Set a value in a configuration file.
    Set(ConfigSetArgs),
    /// Remove a value from a configuration file.
    Unset(ConfigUnsetArgs),
}

/// Arguments for `wolfrs config get`.
#[derive(Debug, Args)]
pub struct ConfigGetArgs {
    /// Dotted configuration key.
    #[arg(value_name = "KEY")]
    pub key: String,
}

/// Arguments for `wolfrs config list`.
#[derive(Debug, Default, Args)]
pub struct ConfigListArgs {}

/// Arguments for `wolfrs config set`.
#[derive(Debug, Args)]
pub struct ConfigSetArgs {
    /// Dotted configuration key.
    #[arg(value_name = "KEY")]
    pub key: String,
    /// TOML value or plain string.
    #[arg(value_name = "VALUE")]
    pub value: String,
    /// Write to `$WOLFRS_HOME/config.toml` instead of the project file.
    #[arg(long)]
    pub global: bool,
    /// Permit replacing a credential value through the command line.
    #[arg(long)]
    pub force: bool,
}

/// Arguments for `wolfrs config unset`.
#[derive(Debug, Args)]
pub struct ConfigUnsetArgs {
    /// Dotted configuration key.
    #[arg(value_name = "KEY")]
    pub key: String,
    /// Remove from `$WOLFRS_HOME/config.toml` instead of the project file.
    #[arg(long)]
    pub global: bool,
}

/// Output format for registry inspection commands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    /// Human-readable output.
    #[default]
    Human,
    /// JSON output.
    Json,
}

/// Arguments for `wolfrs info`.
#[derive(Debug, Args)]
pub struct InfoArgs {
    /// Crate name to inspect.
    #[arg(value_name = "NAME")]
    pub name: String,
    /// Output format.
    #[arg(long, value_enum, default_value_t = OutputFormat::Human)]
    pub format: OutputFormat,
}

/// Arguments for `wolfrs search`.
#[derive(Debug, Args)]
pub struct SearchArgs {
    /// Query string.
    #[arg(value_name = "QUERY")]
    pub query: String,
    /// Maximum number of results.
    #[arg(long, default_value_t = 10, value_name = "N")]
    pub limit: usize,
    /// Output format.
    #[arg(long, value_enum, default_value_t = OutputFormat::Human)]
    pub format: OutputFormat,
}

/// Arguments for `wolfrs tree`.
#[derive(Debug, Default, Args)]
pub struct TreeArgs {
    /// Focus on a package within the workspace.
    #[arg(long, value_name = "NAME")]
    pub package: Option<String>,
}

/// Arguments for `wolfrs metadata`.
#[derive(Debug, Default, Args)]
pub struct MetadataArgs {
    /// Metadata format version (only `1` is supported).
    #[arg(long, default_value_t = 1, value_name = "N")]
    pub format_version: u32,
}

/// Arguments after `--` forwarded to an underlying tool or test binary.
#[derive(Debug, Default, Args)]
pub struct PassThroughArgs {
    /// Arguments forwarded verbatim after `--`.
    #[arg(last = true, value_name = "ARGS", allow_hyphen_values = true)]
    pub args: Vec<OsString>,
}

/// Arguments shared by the Cargo-delegated build commands.
#[derive(Debug, Default, Args)]
pub struct BuildArgs {
    /// Build with optimizations.
    #[arg(short = 'r', long)]
    pub release: bool,
    /// Compile for the given target triple.
    #[arg(long, value_name = "TRIPLE")]
    pub target: Option<String>,
    /// Package to operate on (repeatable).
    #[arg(short = 'p', long = "package", value_name = "SPEC", action = ArgAction::Append)]
    pub packages: Vec<String>,
    /// Operate on every workspace member.
    #[arg(long)]
    pub workspace: bool,
    /// Features to enable (repeatable or comma separated).
    #[arg(short = 'F', long, value_delimiter = ',', value_name = "FEATURES")]
    pub features: Vec<String>,
    /// Enable every feature.
    #[arg(long)]
    pub all_features: bool,
    /// Disable default features.
    #[arg(long)]
    pub no_default_features: bool,
    /// Number of parallel compiler jobs.
    #[arg(short = 'j', long, value_name = "N")]
    pub jobs: Option<u32>,
    /// Permit VCS dirtiness for `fix` and `package`.
    #[arg(long)]
    pub allow_dirty: bool,
    /// Disable the `WolfPilot` adaptive scheduler for this invocation.
    #[arg(long)]
    pub no_wolfpilot: bool,
    /// Arguments forwarded to the program or test binary after `--`.
    #[command(flatten)]
    pub passthrough: PassThroughArgs,
}

/// Arguments for `wolfrs add`.
#[derive(Debug, Args)]
pub struct AddArgs {
    /// Dependency specs (`name` or `name@requirement`).
    #[arg(required = true, value_name = "SPEC")]
    pub specs: Vec<String>,
    /// Add to `[dev-dependencies]`.
    #[arg(long)]
    pub dev: bool,
    /// Add to `[build-dependencies]`.
    #[arg(long)]
    pub build: bool,
    /// Mark the dependency optional.
    #[arg(long)]
    pub optional: bool,
    /// Do not enable default features.
    #[arg(long)]
    pub no_default_features: bool,
    /// Features to enable (repeatable or comma separated).
    #[arg(short = 'F', long, value_delimiter = ',', value_name = "FEATURES")]
    pub features: Vec<String>,
}

/// Arguments for `wolfrs remove`.
#[derive(Debug, Args)]
pub struct RemoveArgs {
    /// Dependency names to remove.
    #[arg(required = true, value_name = "DEP")]
    pub names: Vec<String>,
    /// Remove from `[dev-dependencies]`.
    #[arg(long)]
    pub dev: bool,
    /// Remove from `[build-dependencies]`.
    #[arg(long)]
    pub build: bool,
}

/// Arguments for `wolfrs install`.
#[derive(Debug, Args)]
pub struct InstallArgs {
    /// Crates to install as binaries (Beta; not implemented yet).
    #[arg(value_name = "CRATE")]
    pub crates: Vec<String>,
    /// Explicitly hydrate workspace dependencies into the store.
    #[arg(long)]
    pub project: bool,
    /// Install root for binary installs (Beta).
    #[arg(long, value_name = "DIR")]
    pub root: Option<PathBuf>,
    /// Overwrite existing binaries (Beta).
    #[arg(long)]
    pub force: bool,
}

/// Arguments for `wolfrs update`.
#[derive(Debug, Args)]
pub struct UpdateArgs {
    /// Packages to update; empty updates every dependency.
    #[arg(value_name = "SPEC")]
    pub specs: Vec<String>,
    /// Pin a single package to an exact version.
    #[arg(long, value_name = "VERSION")]
    pub precise: Option<String>,
    /// Resolve without consulting locked versions.
    #[arg(long)]
    pub aggressive: bool,
    /// Always resolve the full transitive graph.
    #[arg(long)]
    pub recursive: bool,
    /// Permit SemVer-breaking updates.
    #[arg(long)]
    pub breaking: bool,
    /// Print the result without writing the lockfile.
    #[arg(long)]
    pub dry_run: bool,
}

/// All planned top-level commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create a package in an existing directory.
    Init(InitArgs),
    /// Create a new package directory.
    New(NewArgs),
    /// Add dependencies to the manifest.
    Add(AddArgs),
    /// Remove dependencies from the manifest.
    Remove(RemoveArgs),
    /// Hydrate a project or install a binary.
    Install(InstallArgs),
    /// Uninstall a binary.
    Uninstall(StubArgs),
    /// Update dependency versions.
    Update(UpdateArgs),
    /// Compile the current package.
    Build(BuildArgs),
    /// Check the current package without producing code.
    Check(BuildArgs),
    /// Run the current package.
    Run(BuildArgs),
    /// Run tests.
    Test(BuildArgs),
    /// Run benchmarks.
    Bench(BuildArgs),
    /// Remove build artifacts.
    Clean(BuildArgs),
    /// Apply compiler suggestions.
    Fix(BuildArgs),
    /// Format source code.
    Fmt(PassThroughArgs),
    /// Run Clippy lints.
    Clippy(PassThroughArgs),
    /// Build documentation.
    Doc(BuildArgs),
    /// Display the dependency tree.
    Tree(TreeArgs),
    /// Search a registry.
    Search(SearchArgs),
    /// Show package information.
    Info(InfoArgs),
    /// Publish a package.
    Publish(StubArgs),
    /// Create a distributable package archive.
    Package(BuildArgs),
    /// Audit dependencies and licenses.
    Audit(StubArgs),
    /// Emit machine-readable workspace metadata.
    Metadata(MetadataArgs),
    /// Inspect or override configuration.
    Config(ConfigArgs),
    /// Inspect or maintain the package and artifact caches.
    Cache(StubArgs),
    /// Analyze build bottlenecks and resource usage.
    Analyze(StubArgs),
    /// Diagnose the local toolchain and environment.
    Doctor(StubArgs),
    /// Manage the WOLFRS installation.
    #[command(name = "self")]
    SelfTool(SelfArgs),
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
            Self::SelfTool(command) => command.command.label(),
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
