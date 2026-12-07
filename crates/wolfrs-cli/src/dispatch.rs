//! Command dispatch.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value as JsonValue, json};
use wolfrs_build::pilot::{self, PilotPlan, PilotRequest, WrapperEnvironment};
use wolfrs_build::{
    BuildOptions, CargoCommand, CargoRunner, SourceReplacement, VendorPackage,
    vendor as vendor_tree, vendor_dir,
};
use wolfrs_config::{
    CONFIG_IO, Config, ConfigError, ConfigLoader, ResourceProfile as ConfigResourceProfile,
    TrustPolicy as ConfigTrustPolicy, parse_value, project_config_path, remove_value,
    render_toml_value, set_value,
};
use wolfrs_core::{ErrorCode, ErrorDomain, REDACTED, WolfError, is_sensitive_key};
use wolfrs_diagnostics::{MessageFormat, SCHEMA_VERSION};
use wolfrs_download::DownloadCoordinator;
use wolfrs_manifest::{
    CRATES_IO_SOURCE, Dependency, DependencyTable, LockedPackage, Lockfile, ManifestEditor,
    ScaffoldOptions, ScaffoldResult, Workspace, find_project_root, init as scaffold_init,
    new as scaffold_new, normalize_source,
};
use wolfrs_registry::{IndexVersion, RegistryBackend, SparseHttpRegistry};
use wolfrs_security::{CompileTimeFacts, TrustPolicyEngine};
use wolfrs_store::{PackageId, Store};

use crate::cli::{
    AddArgs, BuildArgs, Cli, Command, ConfigArgs, ConfigCommand, ConfigFormat, GlobalArgs,
    InfoArgs, InstallArgs, MetadataArgs, OutputFormat, RemoveArgs, ResourceProfile, SearchArgs,
    TreeArgs, TrustPolicyArg, UpdateArgs,
};
use crate::progress;

/// Text produced by a completed command.
///
/// Dispatch returns the exact stdout/stderr text so the process boundary can
/// handle broken pipes and tests can inspect both streams. Long-running phases
/// are the one exception: live progress is written straight to stderr by
/// [`crate::progress`] so it appears while work is happening.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOutput {
    /// Command data or NDJSON success events.
    pub stdout: String,
    /// Human-oriented status messages.
    pub stderr: String,
    /// Process exit code the command reports.
    pub exit_code: u8,
}

impl CommandOutput {
    fn status(message: &str, format: MessageFormat) -> Self {
        match format {
            MessageFormat::Human => Self {
                stdout: String::new(),
                stderr: format!("{message}\n"),
                exit_code: 0,
            },
            MessageFormat::Json => Self {
                stdout: format!(
                    "{}\n",
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "type": "status",
                        "message": message,
                    })
                ),
                stderr: String::new(),
                exit_code: 0,
            },
        }
    }
}

/// Dispatches a parsed invocation.
///
/// Commands scheduled for later roadmap phases return an explicit
/// [`WolfError::not_implemented`] error rather than faking success.
pub async fn execute(cli: &Cli) -> Result<CommandOutput, WolfError> {
    match &cli.command {
        Command::Init(args) => scaffold(&cli.global, &args.path, args.options(), "wolfrs init"),
        Command::New(args) => scaffold(&cli.global, &args.path, args.options(), "wolfrs new"),
        Command::Config(args) => execute_config(&cli.global, args),
        Command::Tree(args) => execute_tree(&cli.global, args).await,
        Command::Metadata(args) => execute_metadata(&cli.global, args).await,
        Command::Info(args) => execute_info(&cli.global, args).await,
        Command::Search(args) => execute_search(&cli.global, args).await,
        Command::Add(args) => execute_add(&cli.global, args).await,
        Command::Remove(args) => execute_remove(&cli.global, args).await,
        Command::Update(args) => execute_update(&cli.global, args).await,
        Command::Install(args) => execute_install(&cli.global, args).await,
        Command::Build(args) => execute_cargo(&cli.global, CargoCommand::Build, args).await,
        Command::Check(args) => execute_cargo(&cli.global, CargoCommand::Check, args).await,
        Command::Run(args) => execute_cargo(&cli.global, CargoCommand::Run, args).await,
        Command::Test(args) => execute_cargo(&cli.global, CargoCommand::Test, args).await,
        Command::Bench(args) => execute_cargo(&cli.global, CargoCommand::Bench, args).await,
        Command::Clean(args) => execute_cargo(&cli.global, CargoCommand::Clean, args).await,
        Command::Fix(args) => execute_cargo(&cli.global, CargoCommand::Fix, args).await,
        Command::Doc(args) => execute_cargo(&cli.global, CargoCommand::Doc, args).await,
        Command::Package(args) => execute_cargo(&cli.global, CargoCommand::Package, args).await,
        command => Err(WolfError::not_implemented(command.label())),
    }
}

async fn execute_tree(global: &GlobalArgs, args: &TreeArgs) -> Result<CommandOutput, WolfError> {
    let (resolution, note) = registry_resolution(global).await?;
    let graph = wolfrs_resolver::DependencyGraph::from_resolution(&resolution);
    let root = args
        .package
        .clone()
        .or_else(|| resolution.roots.iter().next().cloned())
        .unwrap_or_default();
    Ok(CommandOutput {
        stdout: graph.render_tree(&resolution, &root),
        stderr: note.map(|text| format!("{text}\n")).unwrap_or_default(),
        ..CommandOutput::default()
    })
}

async fn execute_metadata(
    global: &GlobalArgs,
    args: &MetadataArgs,
) -> Result<CommandOutput, WolfError> {
    if args.format_version != 1 {
        return Err(WolfError::for_domain(
            wolfrs_core::ErrorCode::new(ErrorDomain::Cli, 2),
            format!(
                "unsupported metadata format version `{}`",
                args.format_version
            ),
        )
        .with_remediation("Use `--format-version 1`."));
    }
    let (resolution, note) = registry_resolution(global).await?;
    let workspace_root = workspace_root(global)?.to_string_lossy().to_string();
    let target_directory = format!("{workspace_root}/target");
    let output =
        wolfrs_resolver::metadata::from_resolution(&resolution, &workspace_root, &target_directory);
    let mut rendered = render_json(&output)?;
    rendered.shrink_to_fit();
    Ok(CommandOutput {
        stdout: rendered,
        stderr: note.map(|text| format!("{text}\n")).unwrap_or_default(),
        ..CommandOutput::default()
    })
}

fn workspace_resolution(global: &GlobalArgs) -> Result<wolfrs_resolver::Resolution, WolfError> {
    let root = workspace_root(global)?;
    let workspace =
        wolfrs_manifest::Workspace::discover(&root, wolfrs_manifest::WorkspaceOptions::default())?;
    let member_names: std::collections::BTreeSet<String> = workspace
        .members
        .iter()
        .map(|member| member.package.name.as_str().to_owned())
        .collect();

    let mut packages = std::collections::BTreeMap::new();
    let mut roots = std::collections::BTreeSet::new();
    for member in &workspace.members {
        let name = member.package.name.as_str().to_owned();
        if member_names.len() == 1 || workspace.root == member.path {
            roots.insert(name.clone());
        }
        let mut dependencies = std::collections::BTreeSet::new();
        for (dep_name, _dependency) in member
            .dependencies
            .iter()
            .chain(member.build_dependencies.iter())
        {
            if member_names.contains(dep_name) {
                dependencies.insert(dep_name.clone());
            }
        }
        packages.insert(
            name.clone(),
            wolfrs_resolver::ResolvedPackage {
                name,
                version: member.package.version.clone(),
                features: std::collections::BTreeSet::new(),
                links: member
                    .manifest
                    .package
                    .as_ref()
                    .and_then(|package| package.links.clone()),
                yanked: false,
                dependencies,
            },
        );
    }
    // Roots default to every workspace member when ambiguous.
    if roots.is_empty() {
        roots = member_names;
    }
    Ok(wolfrs_resolver::Resolution {
        packages,
        roots,
        root_version: None,
    })
}

fn workspace_root(global: &GlobalArgs) -> Result<PathBuf, WolfError> {
    let cwd = current_dir()?;
    let start = match &global.manifest_path {
        Some(path) => {
            if path.is_dir() {
                path.clone()
            } else {
                path.parent().map_or_else(|| cwd.clone(), Path::to_path_buf)
            }
        }
        None => cwd.clone(),
    };
    Ok(find_project_root(start)?.unwrap_or(cwd))
}

async fn execute_info(global: &GlobalArgs, args: &InfoArgs) -> Result<CommandOutput, WolfError> {
    let registry = build_registry(global)?;
    let info = registry.info(&args.name).await?;
    let text = match args.format {
        OutputFormat::Human => render_info(&info),
        OutputFormat::Json => render_json(&info)?,
    };
    Ok(CommandOutput {
        stdout: text,
        stderr: String::new(),
        ..CommandOutput::default()
    })
}

async fn execute_search(
    global: &GlobalArgs,
    args: &SearchArgs,
) -> Result<CommandOutput, WolfError> {
    let registry = build_registry(global)?;
    let results = registry.search(&args.query, args.limit).await?;
    let text = match args.format {
        OutputFormat::Human => render_search(&results),
        OutputFormat::Json => render_json(&results)?,
    };
    Ok(CommandOutput {
        stdout: text,
        stderr: String::new(),
        ..CommandOutput::default()
    })
}

fn build_registry(global: &GlobalArgs) -> Result<SparseHttpRegistry, WolfError> {
    let config = load_config(global)?;
    let home = registry_home();
    SparseHttpRegistry::from_config(&config, home).map_err(Into::into)
}

fn registry_home() -> PathBuf {
    if let Some(home) = std::env::var_os("WOLFRS_HOME") {
        return PathBuf::from(home);
    }
    if let Some(home) = std::env::var_os("CARGO_HOME") {
        return PathBuf::from(home);
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        return PathBuf::from(home).join(".wolfrs");
    }
    PathBuf::from(".wolfrs")
}

fn render_json<T: Serialize>(value: &T) -> Result<String, WolfError> {
    let mut rendered = serde_json::to_string_pretty(value).map_err(|source| {
        WolfError::for_domain(
            ErrorCode::new(ErrorDomain::Cli, 2),
            "could not render JSON output",
        )
        .with_source(source)
    })?;
    rendered.push('\n');
    Ok(rendered)
}

fn render_info(info: &wolfrs_registry::CrateInfo) -> String {
    let rust_version = info.rust_version.as_deref().unwrap_or("unknown");
    let links = info.links.as_deref().unwrap_or("-");
    format!(
        "crate: {}\nversion: {}\nversions: {}\nrust-version: {rust_version}\nyanked: {}\nlinks: {links}\n",
        info.name, info.version, info.versions, info.yanked
    )
}

fn render_search(results: &[wolfrs_registry::SearchResult]) -> String {
    let mut output = String::new();
    for result in results {
        let description = result
            .description
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or("");
        output.push_str(&result.name);
        output.push(' ');
        output.push_str(&result.version);
        if !description.is_empty() {
            output.push_str(" - ");
            output.push_str(description);
        }
        output.push('\n');
    }
    output
}

fn scaffold(
    global: &GlobalArgs,
    destination: &Path,
    options: ScaffoldOptions,
    label: &str,
) -> Result<CommandOutput, WolfError> {
    let result = if label == "wolfrs init" {
        scaffold_init(destination, &options)
    } else {
        scaffold_new(destination, &options)
    }?;
    if global.quiet {
        return Ok(CommandOutput::default());
    }
    let message = scaffold_message(label, &result);
    let mut output = CommandOutput::status(&message, global.message_format.into());
    if global.message_format == crate::cli::MessageFormatArg::Json {
        output.stdout = format!(
            "{}\n",
            json!({
                "schema_version": SCHEMA_VERSION,
                "type": "status",
                "command": label,
                "message": message,
                "package": result.name(),
                "kind": result.kind.as_str(),
                "path": result.root.to_string_lossy(),
                "manifest_path": result.manifest_path.to_string_lossy(),
                "source_path": result.source_path.to_string_lossy(),
                "git_initialized": result.git_initialized,
            })
        );
    }
    Ok(output)
}

fn scaffold_message(label: &str, result: &ScaffoldResult) -> String {
    let vcs = if result.git_initialized {
        " and initialized Git"
    } else {
        ""
    };
    format!(
        "{label}: created {} package `{}` at `{}`{vcs}",
        result.kind.as_str(),
        result.name(),
        result.root.display()
    )
}

fn execute_config(global: &GlobalArgs, args: &ConfigArgs) -> Result<CommandOutput, WolfError> {
    match &args.command {
        ConfigCommand::Get(get) => config_get(global, args, &get.key),
        ConfigCommand::List(_) => config_list(global, args),
        ConfigCommand::Set(set) => config_set(global, args, set),
        ConfigCommand::Unset(unset) => config_unset(global, args, unset),
    }
}

fn config_get(
    global: &GlobalArgs,
    args: &ConfigArgs,
    key: &str,
) -> Result<CommandOutput, WolfError> {
    let config = load_config(global)?;
    let entry = config.require(key)?;
    let value = visible_value(key, &entry.value, args.show_secrets);
    let origin = args.show_origin.then(|| entry.origin.to_string());

    let text = match args.format {
        ConfigFormat::Toml => {
            let mut line = format!("{key} = {}", render_toml_value(&value));
            if let Some(origin) = &origin {
                line.push_str(" # ");
                line.push_str(origin);
            }
            format!("{line}\n")
        }
        ConfigFormat::Json => {
            let mut object = Map::new();
            object.insert("key".to_owned(), JsonValue::String(key.to_owned()));
            object.insert("value".to_owned(), toml_to_json(&value));
            if let Some(origin) = origin {
                object.insert("origin".to_owned(), JsonValue::String(origin));
            }
            format!("{}\n", JsonValue::Object(object))
        }
    };

    Ok(CommandOutput {
        stdout: text,
        stderr: String::new(),
        ..CommandOutput::default()
    })
}

fn config_list(global: &GlobalArgs, args: &ConfigArgs) -> Result<CommandOutput, WolfError> {
    let config = load_config(global)?;
    let mut text = String::new();

    match args.format {
        ConfigFormat::Toml => {
            for (key, entry) in config.iter() {
                let value = visible_value(key, &entry.value, args.show_secrets);
                text.push_str(key);
                text.push_str(" = ");
                text.push_str(&render_toml_value(&value));
                if args.show_origin {
                    text.push_str(" # ");
                    text.push_str(&entry.origin.to_string());
                }
                text.push('\n');
            }
        }
        ConfigFormat::Json => {
            let mut object = Map::new();
            for (key, entry) in config.iter() {
                let value = visible_value(key, &entry.value, args.show_secrets);
                let value = toml_to_json(&value);
                if args.show_origin {
                    object.insert(
                        key.to_owned(),
                        json!({
                            "value": value,
                            "origin": entry.origin.to_string(),
                        }),
                    );
                } else {
                    object.insert(key.to_owned(), value);
                }
            }
            text.push_str(&JsonValue::Object(object).to_string());
            text.push('\n');
        }
    }

    Ok(CommandOutput {
        stdout: text,
        stderr: String::new(),
        ..CommandOutput::default()
    })
}

fn config_set(
    global: &GlobalArgs,
    _args: &ConfigArgs,
    set: &crate::cli::ConfigSetArgs,
) -> Result<CommandOutput, WolfError> {
    let cwd = current_dir()?;
    let project_root = project_root(global, &cwd)?;
    let path = write_path(&cwd, project_root.as_deref(), set.global)?;

    if is_sensitive_key(&set.key) && !set.force {
        return Err(ConfigError::InvalidValue {
            key: set.key.clone(),
            reason: "credential values are redacted by default; pass `--force` to write one"
                .to_owned(),
        }
        .into());
    }

    let value = parse_value(&set.value);
    validate_typed_value(&set.key, &value)?;
    set_value(&path, &set.key, &value)?;

    if global.quiet {
        return Ok(CommandOutput::default());
    }
    Ok(CommandOutput::status(
        &format!("set `{}` in `{}`", set.key, path.display()),
        global.message_format.into(),
    ))
}

fn config_unset(
    global: &GlobalArgs,
    _args: &ConfigArgs,
    unset: &crate::cli::ConfigUnsetArgs,
) -> Result<CommandOutput, WolfError> {
    let cwd = current_dir()?;
    let project_root = project_root(global, &cwd)?;
    let path = write_path(&cwd, project_root.as_deref(), unset.global)?;

    if !remove_value(&path, &unset.key)? {
        return Err(ConfigError::MissingKey {
            key: unset.key.clone(),
        }
        .into());
    }

    if global.quiet {
        return Ok(CommandOutput::default());
    }
    Ok(CommandOutput::status(
        &format!("unset `{}` in `{}`", unset.key, path.display()),
        global.message_format.into(),
    ))
}

fn load_config(global: &GlobalArgs) -> Result<Config, WolfError> {
    let cwd = current_dir()?;
    let root = project_root(global, &cwd)?;
    let mut loader = ConfigLoader::from_process(&cwd)
        .with_workspace_root(root.clone().unwrap_or_else(|| cwd.clone()));

    for assignment in &global.config {
        let Some((key, value)) = assignment.split_once('=') else {
            return Err(WolfError::for_domain(
                wolfrs_config::INVALID_VALUE,
                format!("configuration override `{assignment}` must use `KEY=VALUE`"),
            )
            .with_remediation("Pass overrides as `--config build.linker=lld`."));
        };
        loader = loader.with_override(key, value)?;
    }

    if let Some(profile) = global.profile_resource {
        loader = loader.with_resource_profile(config_profile(profile))?;
    }
    if let Some(policy) = global.trust_policy {
        loader = loader.with_trust_policy(config_trust(policy))?;
    }
    if global.offline || global.frozen {
        loader = loader.with_flag("net.offline", true)?;
    }
    if global.locked || global.frozen {
        loader = loader.with_flag("net.locked", true)?;
    }

    loader.load().map_err(Into::into)
}

fn config_profile(profile: ResourceProfile) -> ConfigResourceProfile {
    match profile {
        ResourceProfile::Fast => ConfigResourceProfile::Fast,
        ResourceProfile::Balanced => ConfigResourceProfile::Balanced,
        ResourceProfile::LowResource => ConfigResourceProfile::LowResource,
    }
}

fn config_trust(policy: TrustPolicyArg) -> ConfigTrustPolicy {
    match policy {
        TrustPolicyArg::Default => ConfigTrustPolicy::Default,
        TrustPolicyArg::Trusted => ConfigTrustPolicy::Trusted,
        TrustPolicyArg::Strict => ConfigTrustPolicy::Strict,
        TrustPolicyArg::Custom => ConfigTrustPolicy::Custom,
    }
}

fn project_root(global: &GlobalArgs, cwd: &Path) -> Result<Option<PathBuf>, WolfError> {
    let start = match &global.manifest_path {
        Some(path) => {
            if path.is_dir() {
                path.clone()
            } else {
                path.parent()
                    .map_or_else(|| cwd.to_path_buf(), Path::to_path_buf)
            }
        }
        None => cwd.to_path_buf(),
    };
    find_project_root(start).map_err(Into::into)
}

fn write_path(cwd: &Path, project_root: Option<&Path>, global: bool) -> Result<PathBuf, WolfError> {
    if global {
        user_config_path()
    } else {
        Ok(project_config_path(project_root.unwrap_or(cwd)))
    }
}

fn user_config_path() -> Result<PathBuf, WolfError> {
    if let Some(home) = std::env::var_os("WOLFRS_HOME") {
        return Ok(PathBuf::from(home).join("config.toml"));
    }
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .ok_or_else(|| {
            WolfError::for_domain(
                CONFIG_IO,
                "could not determine the user home directory for `--global`",
            )
            .with_remediation("Set `WOLFRS_HOME` or `HOME`/`USERPROFILE` to a writable directory.")
        })?;
    Ok(PathBuf::from(home).join(".wolfrs").join("config.toml"))
}

fn current_dir() -> Result<PathBuf, WolfError> {
    std::env::current_dir().map_err(|source| {
        WolfError::for_domain(CONFIG_IO, "could not determine the current directory")
            .with_source(source)
    })
}

fn validate_typed_value(key: &str, value: &toml::Value) -> Result<(), ConfigError> {
    match key {
        "security.trust-policy" => {
            let text = value.as_str().ok_or_else(|| ConfigError::InvalidValue {
                key: key.to_owned(),
                reason: "expected a string trust policy".to_owned(),
            })?;
            ConfigTrustPolicy::parse(text)?;
        }
        "build.resource-profile" => {
            let text = value.as_str().ok_or_else(|| ConfigError::InvalidValue {
                key: key.to_owned(),
                reason: "expected a string resource profile".to_owned(),
            })?;
            ConfigResourceProfile::parse(text)?;
        }
        "build.wolfpilot" | "telemetry.local" | "net.offline" | "net.locked" => {
            if value.as_bool().is_none() {
                return Err(ConfigError::InvalidValue {
                    key: key.to_owned(),
                    reason: "expected `true` or `false`".to_owned(),
                });
            }
        }
        "build.linker" => {
            let text = value.as_str().ok_or_else(|| ConfigError::InvalidValue {
                key: key.to_owned(),
                reason: "expected a string linker name".to_owned(),
            })?;
            pilot::LinkerRequest::parse(text).map_err(|error| ConfigError::InvalidValue {
                key: key.to_owned(),
                reason: error.to_string(),
            })?;
        }
        "build.process-priority" => {
            let text = value.as_str().ok_or_else(|| ConfigError::InvalidValue {
                key: key.to_owned(),
                reason: "expected a string process priority".to_owned(),
            })?;
            pilot::ProcessPriority::parse(text).map_err(|error| ConfigError::InvalidValue {
                key: key.to_owned(),
                reason: error.to_string(),
            })?;
        }
        _ => {}
    }
    Ok(())
}

fn visible_value(key: &str, value: &toml::Value, show_secrets: bool) -> toml::Value {
    if !show_secrets && is_sensitive_key(key) {
        toml::Value::String(REDACTED.to_owned())
    } else {
        value.clone()
    }
}

fn toml_to_json(value: &toml::Value) -> JsonValue {
    match value {
        toml::Value::String(text) => JsonValue::String(text.clone()),
        toml::Value::Integer(number) => JsonValue::from(*number),
        toml::Value::Float(number) => JsonValue::from(*number),
        toml::Value::Boolean(boolean) => JsonValue::from(*boolean),
        toml::Value::Datetime(datetime) => JsonValue::String(datetime.to_string()),
        toml::Value::Array(values) => JsonValue::Array(values.iter().map(toml_to_json).collect()),
        toml::Value::Table(table) => {
            let object: Map<String, JsonValue> = table
                .iter()
                .map(|(key, value)| (key.clone(), toml_to_json(value)))
                .collect();
            JsonValue::Object(object)
        }
    }
}
// Registry-resolved, offline-safe resolution (P4.1 + P4.2).
//
// Local members are always described without network access, so `--offline`
// and `--frozen` never touch the network and never block. External packages
// are prefetched into the resolver snapshot only when online, and a failed
// fetch simply leaves that package absent. `pubgrub::resolve` then decides
// whether the assembled snapshot has a complete solution; when it does not
// (offline, unreachable registry, path/git dependencies) the local workspace
// graph is returned instead so `tree`/`metadata` still answer.
async fn registry_resolution(
    global: &GlobalArgs,
) -> Result<(wolfrs_resolver::Resolution, Option<&'static str>), WolfError> {
    // Bound the prefetch so a pathological dependency graph cannot turn a
    // read-only command into an unbounded crawl.
    const PREFETCH_LIMIT: usize = 512;

    let root = workspace_root(global)?;
    let workspace =
        wolfrs_manifest::Workspace::discover(&root, wolfrs_manifest::WorkspaceOptions::default())?;
    let local = workspace_resolution(global)?;
    if workspace.members.is_empty() {
        return Ok((local, None));
    }

    let member_names: std::collections::BTreeSet<String> = workspace
        .members
        .iter()
        .map(|member| member.package.name.as_str().to_owned())
        .collect();

    let mut snapshot = wolfrs_resolver::Snapshot::new();
    let mut roots: Vec<wolfrs_resolver::RootDependency> = Vec::new();
    // Local members have no registry archive, so no archive checksum applies.
    let local_checksum = "0".repeat(64);

    for member in &workspace.members {
        let name = member.package.name.as_str().to_owned();
        let mut deps = Vec::new();
        for (dep_name, dependency) in &member.dependencies {
            deps.push(to_index_dep(dep_name, dependency, None));
        }
        for (dep_name, dependency) in &member.build_dependencies {
            deps.push(to_index_dep(dep_name, dependency, Some("build")));
        }
        for (dep_name, dependency) in &member.dev_dependencies {
            deps.push(to_index_dep(dep_name, dependency, Some("dev")));
        }
        snapshot.add(
            &name,
            vec![wolfrs_registry::IndexVersion {
                name: name.clone(),
                vers: member.package.version.to_string(),
                deps,
                cksum: local_checksum.clone(),
                features: std::collections::BTreeMap::new(),
                features2: std::collections::BTreeMap::new(),
                yanked: false,
                links: member
                    .manifest
                    .package
                    .as_ref()
                    .and_then(|package| package.links.clone()),
                rust_version: member.package.rust_version.clone(),
                v: None,
            }],
        );
        roots.push(wolfrs_resolver::RootDependency {
            name: name.clone(),
            package: None,
            req: semver::VersionReq::STAR,
            kind: wolfrs_resolver::DependencyKind::Normal,
            optional: false,
            default_features: true,
            features: Vec::new(),
        });
    }

    // The registry backend reads only its local index cache when the effective
    // `net.offline` is set, so warm-cache resolution never opens a socket and
    // `--offline` stays authoritative.
    if let Ok(registry) = build_registry(global) {
        // FEAT-RES-002: bounded speculative prefetch. The transitive closure is
        // discovered wave by wave so independent index requests overlap while
        // the total number of requests stays capped.
        const PREFETCH_CONCURRENCY: usize = 8;
        let mut queue: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for member in &workspace.members {
            for dependency in member
                .dependencies
                .values()
                .chain(member.build_dependencies.values())
                .chain(member.dev_dependencies.values())
            {
                let actual = dependency.package_name().to_owned();
                if !member_names.contains(&actual) {
                    queue.insert(actual);
                }
            }
        }
        let mut seen = member_names.clone();
        let mut fetched = 0usize;
        while !queue.is_empty() && fetched < PREFETCH_LIMIT {
            let batch: Vec<String> = queue.iter().take(PREFETCH_CONCURRENCY).cloned().collect();
            for name in &batch {
                queue.remove(name);
                seen.insert(name.clone());
                fetched += 1;
            }
            let mut tasks = tokio::task::JoinSet::new();
            for name in batch {
                let registry = registry.clone();
                tasks.spawn(async move {
                    let result = registry.fetch_crate_index(&name).await;
                    (name, result)
                });
            }
            while let Some(joined) = tasks.join_next().await {
                let Ok((name, Ok(versions))) = joined else {
                    continue;
                };
                for version in &versions {
                    for dependency in &version.deps {
                        if dependency.optional {
                            continue;
                        }
                        let actual = dependency
                            .package
                            .clone()
                            .unwrap_or_else(|| dependency.name.clone());
                        if !member_names.contains(&actual) && !seen.contains(&actual) {
                            queue.insert(actual);
                        }
                    }
                }
                snapshot.add(&name, versions);
            }
        }
    }

    // `pubgrub::resolve` is the solution authority: if the assembled snapshot
    // cannot satisfy every requirement, the local graph is the honest answer.
    let offline = global.offline || global.frozen;
    let fallback = Some(if offline {
        "note: resolving from the local workspace and warm index cache only"
    } else {
        "note: registry index incomplete; falling back to workspace-only resolution"
    });
    if wolfrs_resolver::pubgrub_select(&snapshot, &roots).is_err() {
        return Ok((local, fallback));
    }

    let host = wolfrs_core::TargetTriple::host();
    let msrv = workspace
        .members
        .iter()
        .find(|member| member.path == workspace.root)
        .and_then(|member| member.package.rust_version.as_deref())
        .and_then(|text| semver::Version::parse(text).ok());
    match wolfrs_resolver::resolve_with_msrv(
        &snapshot,
        &roots,
        wolfrs_resolver::ResolverKind::V3,
        &host,
        msrv.as_ref(),
    ) {
        Ok(resolution) => Ok((resolution, None)),
        Err(_) => Ok((local, fallback)),
    }
}

fn to_index_dep(
    name: &str,
    dependency: &wolfrs_manifest::Dependency,
    kind: Option<&str>,
) -> wolfrs_registry::IndexDependency {
    wolfrs_registry::IndexDependency {
        name: name.to_owned(),
        req: dependency
            .version
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_else(|| "*".to_owned()),
        features: dependency.features.clone(),
        optional: dependency.optional,
        default_features: dependency.default_features,
        target: None,
        kind: kind.map(str::to_owned),
        registry: dependency.registry.clone(),
        package: dependency
            .package
            .as_ref()
            .map(|name| name.as_str().to_owned()),
        public: dependency.public,
    }
}

/// One resolved project plus every index version consulted, ready for lockfile
/// generation and store hydration.
struct ProjectState {
    workspace: Workspace,
    resolution: wolfrs_resolver::Resolution,
    versions: std::collections::BTreeMap<(String, String), IndexVersion>,
    member_names: std::collections::BTreeSet<String>,
    registry: Option<SparseHttpRegistry>,
}

fn cli_failure(message: impl Into<String>) -> WolfError {
    WolfError::for_domain(ErrorCode::new(ErrorDomain::Cli, 2), message)
}

fn store_failure(error: wolfrs_store::StoreError) -> WolfError {
    WolfError::for_domain(ErrorCode::new(ErrorDomain::Store, 1), error.to_string())
        .with_source(error)
}

fn resolve_failure(message: impl Into<String>) -> WolfError {
    WolfError::for_domain(ErrorCode::new(ErrorDomain::Resolve, 1), message)
}

fn lock_failure(message: impl Into<String>) -> WolfError {
    WolfError::for_domain(ErrorCode::new(ErrorDomain::Store, 2), message)
        .with_remediation("Run `wolfrs update` without `--locked` to regenerate Cargo.lock.")
}

/// Resolves the whole workspace, including dev roots, against the registry.
///
/// `pin` restricts one crate to an exact version, implementing `update --precise`.
async fn resolve_project(
    global: &GlobalArgs,
    pin: Option<(&str, &str)>,
) -> Result<ProjectState, WolfError> {
    const PREFETCH_LIMIT: usize = 2048;
    const PREFETCH_CONCURRENCY: usize = 32;

    let root = workspace_root(global)?;
    let workspace = Workspace::discover(&root, wolfrs_manifest::WorkspaceOptions::default())?;
    if workspace.members.is_empty() {
        return Err(cli_failure(
            "no packages were found in this workspace; run `wolfrs init` first",
        ));
    }
    let member_names: std::collections::BTreeSet<String> = workspace
        .members
        .iter()
        .map(|member| member.package.name.as_str().to_owned())
        .collect();

    let mut snapshot = wolfrs_resolver::Snapshot::new();
    let mut roots: Vec<wolfrs_resolver::RootDependency> = Vec::new();
    let local_checksum = "0".repeat(64);
    for member in &workspace.members {
        let name = member.package.name.as_str().to_owned();
        let mut deps = Vec::new();
        for (dep_name, dependency) in &member.dependencies {
            deps.push(to_index_dep(dep_name, dependency, None));
        }
        for (dep_name, dependency) in &member.build_dependencies {
            deps.push(to_index_dep(dep_name, dependency, Some("build")));
        }
        for (dep_name, dependency) in &member.dev_dependencies {
            deps.push(to_index_dep(dep_name, dependency, Some("dev")));
        }
        snapshot.add(
            &name,
            vec![IndexVersion {
                name: name.clone(),
                vers: member.package.version.to_string(),
                deps,
                cksum: local_checksum.clone(),
                features: std::collections::BTreeMap::new(),
                features2: std::collections::BTreeMap::new(),
                yanked: false,
                links: member
                    .manifest
                    .package
                    .as_ref()
                    .and_then(|package| package.links.clone()),
                rust_version: member.package.rust_version.clone(),
                v: None,
            }],
        );
        roots.push(wolfrs_resolver::RootDependency {
            name: name.clone(),
            package: None,
            req: semver::VersionReq::STAR,
            kind: wolfrs_resolver::DependencyKind::Normal,
            optional: false,
            default_features: true,
            features: Vec::new(),
        });
        // Cargo locks dev-dependencies of workspace members; resolve them as
        // roots so their transitive normal/build closure is present.
        for (dep_name, dependency) in &member.dev_dependencies {
            if dependency.optional {
                continue;
            }
            roots.push(wolfrs_resolver::RootDependency {
                name: dep_name.clone(),
                package: dependency
                    .package
                    .as_ref()
                    .map(|name| name.as_str().to_owned()),
                req: dependency
                    .version
                    .clone()
                    .unwrap_or(semver::VersionReq::STAR),
                kind: wolfrs_resolver::DependencyKind::Dev,
                optional: false,
                default_features: dependency.default_features,
                features: dependency.features.clone(),
            });
        }
    }

    let mut queue: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for member in &workspace.members {
        for dependency in member
            .dependencies
            .values()
            .chain(member.build_dependencies.values())
            .chain(member.dev_dependencies.values())
        {
            let actual = dependency.package_name().to_owned();
            if member_names.contains(&actual) {
                continue;
            }
            if dependency.version.is_none() && !dependency.workspace {
                return Err(cli_failure(format!(
                    "dependency `{actual}` is not a workspace member; only registry dependencies and workspace members are supported"
                ))
                .with_remediation(
                    "Add the package to the workspace or specify a registry version requirement.",
                ));
            }
            queue.insert(actual);
        }
    }

    let registry = build_registry(global).ok();
    let mut versions: std::collections::BTreeMap<(String, String), IndexVersion> =
        std::collections::BTreeMap::new();
    let mut seen = member_names.clone();
    let mut fetched = 0usize;
    while !queue.is_empty() && fetched < PREFETCH_LIMIT {
        let Some(registry) = registry.as_ref() else {
            return Err(cli_failure(
                "registry access is required to resolve dependencies",
            ));
        };
        let batch: Vec<String> = queue.iter().take(PREFETCH_CONCURRENCY).cloned().collect();
        for name in &batch {
            queue.remove(name);
            seen.insert(name.clone());
            fetched += 1;
        }
        for name in &batch {
            progress::transfer("Fetching", name);
        }
        let mut tasks = tokio::task::JoinSet::new();
        for name in batch {
            let registry = registry.clone();
            tasks.spawn(async move {
                let result = registry.fetch_crate_index(&name).await;
                (name, result)
            });
        }
        while let Some(joined) = tasks.join_next().await {
            let Ok((name, result)) = joined else {
                continue;
            };
            let mut entries = result.map_err(WolfError::from)?;
            if let Some((pin_name, pin_version)) = pin
                && name == pin_name
            {
                entries.retain(|entry| entry.vers == pin_version);
                if entries.is_empty() {
                    return Err(cli_failure(format!(
                        "`{pin_name} {pin_version}` is not present in the registry index"
                    )));
                }
            }
            for entry in &entries {
                versions.insert((name.clone(), entry.vers.clone()), entry.clone());
            }
            // Follow only the newest version's dependencies. Following every
            // version drags in decades of historical dependencies (and their
            // target-specific crates), which turns a small build into a crawl.
            let newest = entries.iter().max_by(|left, right| {
                match (
                    semver::Version::parse(&left.vers),
                    semver::Version::parse(&right.vers),
                ) {
                    (Ok(left), Ok(right)) => left.cmp(&right),
                    _ => left.vers.cmp(&right.vers),
                }
            });
            if let Some(entry) = newest {
                for dependency in &entry.deps {
                    // Dev-dependencies of transitive crates are never built by
                    // Cargo; only workspace members' dev-dependencies are roots.
                    if dependency.optional || dependency.kind.as_deref() == Some("dev") {
                        continue;
                    }
                    let actual = dependency
                        .package
                        .clone()
                        .unwrap_or_else(|| dependency.name.clone());
                    if !seen.contains(&actual) && !member_names.contains(&actual) {
                        queue.insert(actual);
                    }
                }
            }
            snapshot.add(&name, entries);
        }
    }

    // The prefetch walk follows only each crate's newest version, but the
    // multi-version resolver may select an older version whose extra (often
    // optional, default-feature) dependencies were never queued. Close the
    // candidate closure here: every version that satisfies a reachable
    // requirement contributes its dependency names, and any missing index is
    // fetched before solving.
    for _ in 0..3 {
        let Some(registry) = registry.as_ref() else {
            break;
        };
        let mut referenced: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut visited: std::collections::BTreeSet<(String, String)> =
            std::collections::BTreeSet::new();
        // Seed from the workspace members' own requirements: the `roots`
        // vector also carries member entry points whose requirement is `*`.
        let mut pending: Vec<(String, semver::VersionReq)> = workspace
            .members
            .iter()
            .flat_map(|member| {
                member
                    .dependencies
                    .values()
                    .chain(member.build_dependencies.values())
                    .chain(member.dev_dependencies.values())
            })
            .filter(|dependency| !dependency.optional)
            .map(|dependency| {
                (
                    dependency.package_name().to_owned(),
                    dependency
                        .version
                        .clone()
                        .unwrap_or(semver::VersionReq::STAR),
                )
            })
            .collect();
        let mut steps = 0usize;
        while let Some((name, req)) = pending.pop() {
            steps += 1;
            if steps > 200_000 || member_names.contains(&name) {
                continue;
            }
            for entry in snapshot.versions(&name) {
                let Ok(version) = semver::Version::parse(&entry.vers) else {
                    continue;
                };
                if !req.matches(&version) || !visited.insert((name.clone(), entry.vers.clone())) {
                    continue;
                }
                for dependency in &entry.deps {
                    if dependency.kind.as_deref() == Some("dev") {
                        continue;
                    }
                    let actual = dependency
                        .package
                        .clone()
                        .unwrap_or_else(|| dependency.name.clone());
                    if member_names.contains(&actual) {
                        continue;
                    }
                    referenced.insert(actual.clone());
                    if let Ok(dep_req) = semver::VersionReq::parse(&dependency.req) {
                        pending.push((actual, dep_req));
                    }
                }
            }
        }
        let missing: Vec<String> = referenced
            .into_iter()
            .filter(|name| !seen.contains(name) && !snapshot.contains(name))
            .collect();
        if missing.is_empty() {
            break;
        }
        for chunk in missing.chunks(PREFETCH_CONCURRENCY) {
            let mut tasks = tokio::task::JoinSet::new();
            for name in chunk {
                seen.insert(name.clone());
                let registry = registry.clone();
                let name = name.clone();
                tasks.spawn(async move {
                    let result = registry.fetch_crate_index(&name).await;
                    (name, result)
                });
            }
            while let Some(joined) = tasks.join_next().await {
                let Ok((name, result)) = joined else {
                    continue;
                };
                let entries = result.map_err(WolfError::from)?;
                for entry in &entries {
                    versions.insert((name.clone(), entry.vers.clone()), entry.clone());
                }
                snapshot.add(&name, entries);
            }
        }
    }

    progress::phase("🐾", "Resolving", "version graph");
    let host = wolfrs_core::TargetTriple::host();
    let msrv = workspace
        .members
        .iter()
        .find(|member| member.path == workspace.root)
        .and_then(|member| member.package.rust_version.as_deref())
        .and_then(|text| semver::Version::parse(text).ok());
    let resolution = wolfrs_resolver::resolve_with_msrv(
        &snapshot,
        &roots,
        wolfrs_resolver::ResolverKind::V3,
        &host,
        msrv.as_ref(),
    )?;
    Ok(ProjectState {
        workspace,
        resolution,
        versions,
        member_names,
        registry,
    })
}

fn registry_source(state: &ProjectState) -> String {
    let source = match &state.registry {
        Some(registry) => {
            normalize_source(registry.index_url()).unwrap_or_else(|_| CRATES_IO_SOURCE.to_owned())
        }
        None => CRATES_IO_SOURCE.to_owned(),
    };
    if source.starts_with("registry+") || source.starts_with("git+") {
        source
    } else {
        // A git/sparse registry index URL is recorded as a registry source in
        // `Cargo.lock`; the prefix is what makes it a source id rather than a
        // bare URL.
        format!("registry+{source}")
    }
}

/// Builds a deterministic lockfile from a resolved project.
fn build_lockfile(
    state: &ProjectState,
    previous: Option<&Lockfile>,
) -> Result<Lockfile, WolfError> {
    let version = previous.map_or(4, |lock| lock.version);
    let mut lock = Lockfile::new(version).map_err(WolfError::from)?;
    if version == 3
        && let Some(previous) = previous
    {
        lock.metadata = previous.metadata.clone();
    }
    let source = registry_source(state);
    // Cargo lock dependency strings carry a version only when the same crate
    // name is locked more than once.
    let mut version_counts: std::collections::BTreeMap<&str, std::collections::BTreeSet<String>> =
        std::collections::BTreeMap::new();
    for package in state.resolution.packages.values() {
        version_counts
            .entry(package.name.as_str())
            .or_default()
            .insert(package.version.to_string());
    }
    let lock_dependency = |name: &str, version: &str, duplicated: bool| {
        if duplicated {
            format!("{name} {version}")
        } else {
            name.to_owned()
        }
    };

    for package in state.resolution.packages.values() {
        let name = &package.name;
        let version = package.version.to_string();
        let local = state.member_names.contains(name);
        let mut checksum = None;
        if !local {
            let entry = state
                .versions
                .get(&(name.clone(), version.clone()))
                .ok_or_else(|| {
                    cli_failure(format!(
                        "registry index has no `{name} {version}` entry needed for Cargo.lock"
                    ))
                })?;
            if let Some(existing) = previous
                && let Some(previous_package) = existing.package(name, &version)
                && let Some(previous_checksum) = &previous_package.checksum
                && !previous_checksum.eq_ignore_ascii_case(&entry.cksum)
            {
                return Err(WolfError::for_domain(
                    ErrorCode::new(ErrorDomain::Store, 3),
                    format!(
                        "Cargo.lock checksum for `{name} {version}` does not match the registry index"
                    ),
                )
                .with_remediation("Remove the tampered lockfile entry and regenerate it."));
            }
            checksum = Some(entry.cksum.clone());
        }
        let mut dependencies: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        for dependency in &package.dependencies {
            if let Some(selected) = state.resolution.packages.get(dependency) {
                let duplicated = version_counts
                    .get(selected.name.as_str())
                    .is_some_and(|set| set.len() > 1);
                dependencies.insert(lock_dependency(
                    &selected.name,
                    &selected.version.to_string(),
                    duplicated,
                ));
            }
        }
        if local
            && let Some(member) = state
                .workspace
                .members
                .iter()
                .find(|member| member.package.name.as_str() == name.as_str())
        {
            for dependency in member
                .dependencies
                .values()
                .chain(member.build_dependencies.values())
                .chain(member.dev_dependencies.values())
            {
                let actual = dependency.package_name();
                for selected in state
                    .resolution
                    .packages
                    .values()
                    .filter(|selected| selected.name == actual)
                {
                    let duplicated = version_counts
                        .get(selected.name.as_str())
                        .is_some_and(|set| set.len() > 1);
                    dependencies.insert(lock_dependency(
                        &selected.name,
                        &selected.version.to_string(),
                        duplicated,
                    ));
                }
            }
        }
        lock.packages.push(LockedPackage {
            name: name.clone(),
            version,
            source: (!local).then(|| source.clone()),
            checksum,
            dependencies: dependencies.into_iter().collect(),
        });
    }
    lock.normalize();
    Ok(lock)
}

/// Compares a generated lockfile with the file on disk and writes it unless
/// `--locked` forbids the change.
fn commit_lockfile(
    global: &GlobalArgs,
    path: &Path,
    lock: &Lockfile,
) -> Result<Option<String>, WolfError> {
    let rendered = lock.render();
    let existing = std::fs::read_to_string(path).ok();
    if existing.as_deref() == Some(rendered.as_str()) {
        return Ok(None);
    }
    if global.locked || global.frozen {
        return Err(lock_failure(
            "Cargo.lock is out of date and `--locked` forbids changing it",
        ));
    }
    lock.save(path).map_err(WolfError::from)?;
    Ok(Some(rendered))
}

fn lock_path(state: &ProjectState) -> PathBuf {
    state.workspace.root.join("Cargo.lock")
}

fn target_manifest(global: &GlobalArgs, state: &ProjectState) -> Result<PathBuf, WolfError> {
    if let Some(path) = &global.manifest_path {
        return Ok(if path.is_dir() {
            path.join("Cargo.toml")
        } else {
            path.clone()
        });
    }
    if state.workspace.members.len() == 1 {
        return Ok(state.workspace.members[0].manifest_path.clone());
    }
    state
        .workspace
        .members
        .iter()
        .find(|member| member.path == state.workspace.root)
        .map(|member| member.manifest_path.clone())
        .ok_or_else(|| {
            cli_failure("this workspace has several members; pass `--manifest-path` to select one")
        })
}

fn parse_spec(spec: &str) -> Result<(String, Option<semver::VersionReq>), WolfError> {
    let (name, requirement) = match spec.rsplit_once('@') {
        Some((name, requirement)) if !requirement.is_empty() => (name, Some(requirement)),
        _ => (spec, None),
    };
    if name.is_empty() {
        return Err(cli_failure(format!("invalid dependency spec `{spec}`")));
    }
    let requirement = match requirement {
        Some(text) => Some(semver::VersionReq::parse(text).map_err(|error| {
            cli_failure(format!("invalid version requirement `{text}`: {error}"))
        })?),
        None => None,
    };
    Ok((name.to_owned(), requirement))
}

fn select_dependency_table(dev: bool, build: bool) -> DependencyTable {
    if build {
        DependencyTable::BuildDependencies
    } else if dev {
        DependencyTable::DevDependencies
    } else {
        DependencyTable::Dependencies
    }
}

/// Resolves the concrete version for a spec's version requirement.
///
/// An exact version requirement pins the version; a range (or no
/// requirement) selects the highest indexed version that satisfies it.
async fn resolve_spec_version(
    registry: Option<&SparseHttpRegistry>,
    name: &str,
    requirement: Option<&semver::VersionReq>,
) -> Result<String, WolfError> {
    if let Some(req) = requirement
        && let Ok(version) = semver::Version::parse(&req.to_string())
    {
        return Ok(version.to_string());
    }
    let registry =
        registry.ok_or_else(|| cli_failure("registry access is required to choose a version"))?;
    let entries = registry
        .fetch_crate_index(name)
        .await
        .map_err(WolfError::from)?;
    let mut candidates: Vec<&IndexVersion> = entries.iter().filter(|entry| !entry.yanked).collect();
    if let Some(req) = requirement {
        candidates.retain(|entry| {
            semver::Version::parse(&entry.vers).is_ok_and(|version| req.matches(&version))
        });
    }
    candidates.sort_by_key(|entry| semver::Version::parse(&entry.vers).ok());
    candidates
        .last()
        .map(|entry| entry.vers.clone())
        .ok_or_else(|| cli_failure(format!("crate `{name}` has no published versions")))
}

/// Finds the index entry for one exact crate version.
async fn find_registry_entry(
    state: &ProjectState,
    registry: &SparseHttpRegistry,
    name: &str,
    version: &str,
) -> Result<Option<IndexVersion>, WolfError> {
    if let Some(entry) = state.versions.get(&(name.to_owned(), version.to_owned())) {
        return Ok(Some(entry.clone()));
    }
    let entries = registry
        .fetch_crate_index(name)
        .await
        .map_err(WolfError::from)?;
    Ok(entries.into_iter().find(|entry| entry.vers == version))
}

/// Loads the effective trust policy for policy preflights.
fn effective_trust_policy(global: &GlobalArgs) -> Result<ConfigTrustPolicy, WolfError> {
    let config = load_config(global)?;
    config.trust_policy().map_err(WolfError::from)
}

/// Maps a policy-inspection failure to a CLI-domain error.
fn policy_failure(error: crate::policy::PolicyError) -> WolfError {
    WolfError::for_domain(
        ErrorCode::new(ErrorDomain::Cli, 3),
        format!("crate policy check failed: {error}"),
    )
}

async fn execute_add(global: &GlobalArgs, args: &AddArgs) -> Result<CommandOutput, WolfError> {
    let state = resolve_project(global, None).await?;
    let trust_policy = effective_trust_policy(global)?;
    let manifest_path = target_manifest(global, &state)?;
    let original = std::fs::read_to_string(&manifest_path).map_err(|source| {
        WolfError::for_domain(
            ErrorCode::new(ErrorDomain::Manifest, 1),
            format!("could not read `{}`", manifest_path.display()),
        )
        .with_source(source)
    })?;
    let mut editor = ManifestEditor::open(&manifest_path).map_err(WolfError::from)?;
    let table = select_dependency_table(args.dev, args.build);
    let mut added = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    for spec in &args.specs {
        let (name, requirement) = parse_spec(spec)?;
        wolfrs_core::PackageName::new(name.clone())
            .map_err(|error| cli_failure(format!("invalid crate name `{name}`: {error}")))?;
        let requirement = match requirement {
            Some(requirement) => requirement,
            None => {
                let registry = state.registry.as_ref().ok_or_else(|| {
                    cli_failure("registry access is required to choose a version; pass `name@version` while offline")
                })?;
                let versions = registry.fetch_crate_index(&name).await?;
                let latest = versions
                    .iter()
                    .filter(|entry| !entry.yanked)
                    .max_by_key(|entry| semver::Version::parse(&entry.vers).ok())
                    .ok_or_else(|| {
                        cli_failure(format!("crate `{name}` has no published versions"))
                    })?;
                semver::VersionReq::parse(&latest.vers)
                    .map_err(|error| cli_failure(error.to_string()))?
            }
        };
        // Trust-policy preflight: inspect the crate archive for `build.rs`
        // and proc-macro usage before the manifest is written.
        let version =
            resolve_spec_version(state.registry.as_ref(), &name, Some(&requirement)).await?;
        if let Some(registry) = state.registry.as_ref()
            && let Some(entry) = find_registry_entry(&state, registry, &name, &version).await?
        {
            match crate::policy::check_registry_crate(registry, &name, &version, &entry.cksum).await
            {
                Ok(facts) => match crate::policy::decide(trust_policy, facts.is_unapproved()) {
                    crate::policy::PolicyDecision::Block => {
                        return Err(cli_failure(format!(
                            "crate `{name} {version}` triggers compile-time code execution; trust policy `strict` blocks unapproved build.rs/proc-macro crates"
                        )));
                    }
                    crate::policy::PolicyDecision::Warn => {
                        warnings.push(format!(
                            "warning: crate `{name} {version}` triggers compile-time code execution; trust policy `default` allows it with a warning"
                        ));
                    }
                    crate::policy::PolicyDecision::Allow => {}
                },
                Err(error) => return Err(policy_failure(error)),
            }
        }
        let dependency = Dependency {
            name: name.clone(),
            package: None,
            version: Some(requirement),
            path: None,
            git: None,
            branch: None,
            tag: None,
            rev: None,
            registry: None,
            workspace: false,
            optional: args.optional,
            default_features: !args.no_default_features,
            features: args.features.clone(),
            public: false,
        };
        editor
            .set_dependency(table, &name, &dependency)
            .map_err(WolfError::from)?;
        added.push(name);
    }

    editor.save().map_err(WolfError::from)?;
    let outcome = async {
        let state = resolve_project(global, None).await?;
        let previous = Lockfile::load_optional(lock_path(&state)).map_err(WolfError::from)?;
        let lock = build_lockfile(&state, previous.as_ref())?;
        commit_lockfile(global, &lock_path(&state), &lock)?;
        Ok::<(), WolfError>(())
    }
    .await;
    if let Err(error) = outcome {
        let _ = std::fs::write(&manifest_path, original);
        return Err(error);
    }
    if global.quiet {
        return Ok(CommandOutput::default());
    }
    let mut output = CommandOutput::status(
        &format!("added {}", added.join(", ")),
        global.message_format.into(),
    );
    for warning in &warnings {
        output.stderr.push_str(warning);
        output.stderr.push('\n');
    }
    Ok(output)
}

async fn execute_remove(
    global: &GlobalArgs,
    args: &RemoveArgs,
) -> Result<CommandOutput, WolfError> {
    let state = resolve_project(global, None).await?;
    let manifest_path = target_manifest(global, &state)?;
    let original = std::fs::read_to_string(&manifest_path).map_err(|source| {
        WolfError::for_domain(
            ErrorCode::new(ErrorDomain::Manifest, 1),
            format!("could not read `{}`", manifest_path.display()),
        )
        .with_source(source)
    })?;
    let mut editor = ManifestEditor::open(&manifest_path).map_err(WolfError::from)?;
    let tables: Vec<DependencyTable> = if args.dev || args.build {
        vec![select_dependency_table(args.dev, args.build)]
    } else {
        vec![
            DependencyTable::Dependencies,
            DependencyTable::DevDependencies,
            DependencyTable::BuildDependencies,
        ]
    };
    let mut removed = Vec::new();
    for name in &args.names {
        let mut found = false;
        for table in &tables {
            if editor
                .remove_dependency(*table, name)
                .map_err(WolfError::from)?
            {
                found = true;
            }
        }
        if found {
            removed.push(name.clone());
        } else {
            return Err(cli_failure(format!(
                "`{name}` is not a dependency in `{}`",
                manifest_path.display()
            )));
        }
    }
    editor.save().map_err(WolfError::from)?;
    let outcome = async {
        let state = resolve_project(global, None).await?;
        let previous = Lockfile::load_optional(lock_path(&state)).map_err(WolfError::from)?;
        let lock = build_lockfile(&state, previous.as_ref())?;
        commit_lockfile(global, &lock_path(&state), &lock)?;
        Ok::<(), WolfError>(())
    }
    .await;
    if let Err(error) = outcome {
        let _ = std::fs::write(&manifest_path, original);
        return Err(error);
    }
    if global.quiet {
        return Ok(CommandOutput::default());
    }
    Ok(CommandOutput::status(
        &format!("removed {}", removed.join(", ")),
        global.message_format.into(),
    ))
}

async fn execute_update(
    global: &GlobalArgs,
    args: &UpdateArgs,
) -> Result<CommandOutput, WolfError> {
    let pin = match (&args.precise, args.specs.as_slice()) {
        (Some(version), [name]) => Some((name.as_str(), version.as_str())),
        (Some(_), _) => {
            return Err(cli_failure(
                "`--precise` requires exactly one package specification",
            ));
        }
        (None, _) => None,
    };
    let state = resolve_project(global, pin).await?;
    let path = lock_path(&state);
    let previous = Lockfile::load_optional(&path).map_err(WolfError::from)?;
    let lock = build_lockfile(&state, previous.as_ref())?;
    let changed = previous.as_ref() != Some(&lock);
    let mut stdout = String::new();
    if args.dry_run {
        if changed {
            stdout.push_str(&lock.render());
        }
        return Ok(CommandOutput {
            stdout,
            ..CommandOutput::default()
        });
    }
    commit_lockfile(global, &path, &lock)?;
    if global.quiet {
        return Ok(CommandOutput::default());
    }
    let message = if changed {
        format!("updated Cargo.lock ({} packages)", lock.package_count())
    } else {
        "Cargo.lock is already up to date".to_owned()
    };
    Ok(CommandOutput::status(
        &message,
        global.message_format.into(),
    ))
}

async fn execute_install(
    global: &GlobalArgs,
    args: &InstallArgs,
) -> Result<CommandOutput, WolfError> {
    if !args.crates.is_empty() || args.root.is_some() {
        return Err(WolfError::not_implemented("wolfrs install <crate>"));
    }
    let _ = (args.project, args.force);
    let trust_policy = effective_trust_policy(global)?;
    let allowlist = trusted_allowlist(global)?;
    let state = resolve_project(global, None).await?;
    let lock_path = lock_path(&state);
    let previous = Lockfile::load_optional(&lock_path).map_err(WolfError::from)?;
    let lock = build_lockfile(&state, previous.as_ref())?;
    commit_lockfile(global, &lock_path, &lock)?;

    let (store, hydrated, warnings) =
        hydrate_dependencies(&state, trust_policy, &allowlist).await?;
    let mut materialized = 0usize;
    for package in &hydrated {
        let target = state
            .workspace
            .root
            .join("target")
            .join("wolfrs")
            .join("deps")
            .join(format!("{}-{}", package.id.name, package.id.version));
        store
            .materialize(&package.id, &target)
            .map_err(store_failure)?;
        materialized += 1;
    }

    if global.quiet {
        return Ok(CommandOutput::default());
    }
    let downloaded = hydrated.iter().filter(|package| package.downloaded).count();
    let mut output = CommandOutput::status(
        &format!(
            "hydrated {downloaded} package(s) into the store and materialized {materialized} into target/wolfrs/deps"
        ),
        global.message_format.into(),
    );
    for warning in &warnings {
        output.stderr.push_str(warning);
        output.stderr.push('\n');
    }
    Ok(output)
}

/// One hydrated dependency, ready for materialization or vendoring.
struct HydratedPackage {
    id: PackageId,
    checksum: String,
    downloaded: bool,
}

/// Ensures every non-member resolved package is verified in the store and
/// passes the compile-time trust policy before the build tool is invoked.
///
/// Packages already in the store are inspected from their extracted files;
/// packages fetched for the first time are inspected from the verified archive.
async fn hydrate_dependencies(
    state: &ProjectState,
    trust_policy: ConfigTrustPolicy,
    allowlist: &[String],
) -> Result<(Store, Vec<HydratedPackage>, Vec<String>), WolfError> {
    let store = Store::open(Store::default_root()).map_err(store_failure)?;
    let engine = TrustPolicyEngine::new(trust_policy).with_allowlist(allowlist.iter().cloned());
    let downloads = registry_home().join("downloads");
    std::fs::create_dir_all(&downloads).map_err(|source| {
        WolfError::for_domain(
            ErrorCode::new(ErrorDomain::Store, 4),
            format!("could not create `{}`", downloads.display()),
        )
        .with_source(source)
    })?;
    let coordinator = DownloadCoordinator::with_defaults(8);

    let mut hydrated = Vec::new();
    let mut warnings = Vec::new();
    for package in state.resolution.packages.values() {
        let name = &package.name;
        if state.member_names.contains(name) {
            continue;
        }
        let version = package.version.to_string();
        let entry = state
            .versions
            .get(&(name.clone(), version.clone()))
            .ok_or_else(|| {
                cli_failure(format!(
                    "registry index has no `{name} {version}` entry needed for this build"
                ))
            })?;
        let id = PackageId::new(name.clone(), version.clone());
        let (facts, downloaded) = if store.manifest(&id).map_err(store_failure)?.is_some() {
            (store_crate_facts(&store, &id)?, false)
        } else {
            let registry = state.registry.as_ref().ok_or_else(|| {
                cli_failure("registry access is required to download dependencies")
            })?;
            progress::transfer("Downloading", &format!("{name} v{version}"));
            let url = registry.download_url(name, &version, &entry.cksum).await?;
            let destination = downloads.join(format!("{name}-{version}.crate"));
            coordinator
                .download(&url, &entry.cksum, &destination)
                .await?;
            let bytes = std::fs::read(&destination).map_err(|source| {
                WolfError::for_domain(
                    ErrorCode::new(ErrorDomain::Store, 5),
                    format!(
                        "could not read downloaded archive `{}`",
                        destination.display()
                    ),
                )
                .with_source(source)
            })?;
            let facts =
                wolfrs_security::facts_from_crate_bytes(&bytes).map_err(security_failure)?;
            let _ = std::fs::remove_file(&destination);
            let (sha256, archive) = store.store_archive(&bytes).map_err(store_failure)?;
            if !sha256.eq_ignore_ascii_case(&entry.cksum) {
                return Err(WolfError::for_domain(
                    ErrorCode::new(ErrorDomain::Store, 3),
                    format!("archive checksum mismatch for `{name} {version}`"),
                ));
            }
            store
                .extract_crate(&archive, &sha256, &id)
                .map_err(store_failure)?;
            (facts, true)
        };
        if let Some(warning) = apply_policy(&engine, name, &version, &facts)? {
            warnings.push(warning);
        }
        hydrated.push(HydratedPackage {
            id,
            checksum: entry.cksum.clone(),
            downloaded,
        });
    }
    Ok((store, hydrated, warnings))
}

/// Reads compile-time facts from a package already extracted into the store.
fn store_crate_facts(store: &Store, package: &PackageId) -> Result<CompileTimeFacts, WolfError> {
    let missing = || {
        WolfError::for_domain(
            ErrorCode::new(ErrorDomain::Store, 1),
            format!(
                "package `{} {}` is not hydrated in the store",
                package.name, package.version
            ),
        )
    };
    let files = store
        .manifest(package)
        .map_err(store_failure)?
        .ok_or_else(missing)?;
    let manifest = files
        .iter()
        .find(|file| file.path == "Cargo.toml")
        .ok_or_else(missing)?;
    let path = store.blob_path(&manifest.blob).map_err(store_failure)?;
    let text = std::fs::read_to_string(&path).map_err(|source| {
        WolfError::for_domain(
            ErrorCode::new(ErrorDomain::Store, 1),
            format!("could not read `{}`", path.display()),
        )
        .with_source(source)
    })?;
    let mut facts = wolfrs_security::facts_from_manifest(&text).map_err(security_failure)?;
    facts.has_build_script =
        facts.has_build_script || files.iter().any(|file| file.path == "build.rs");
    Ok(facts)
}

/// Converts a policy evaluation into a warning or a blocking error.
fn apply_policy(
    engine: &TrustPolicyEngine,
    name: &str,
    version: &str,
    facts: &CompileTimeFacts,
) -> Result<Option<String>, WolfError> {
    match engine.evaluate(name, facts) {
        crate::policy::PolicyDecision::Allow => Ok(None),
        crate::policy::PolicyDecision::Warn => Ok(Some(format!(
            "warning: crate `{name} {version}` triggers compile-time code execution; trust policy `default` allows it with a warning"
        ))),
        crate::policy::PolicyDecision::Block => Err(WolfError::for_domain(
            ErrorCode::new(ErrorDomain::Security, 1),
            format!(
                "crate `{name} {version}` triggers compile-time code execution; trust policy `strict` blocks unapproved build.rs/proc-macro crates"
            ),
        )),
    }
}

/// Reads the explicit build-time approval list from configuration.
///
/// Both `security.trusted-crates = "a,b"` and a TOML array are accepted.
fn trusted_allowlist(global: &GlobalArgs) -> Result<Vec<String>, WolfError> {
    let config = load_config(global)?;
    let Some(entry) = config.get("security.trusted-crates") else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    match &entry.value {
        toml::Value::String(text) => {
            names.extend(text.split(',').map(|name| name.trim().to_owned()));
        }
        toml::Value::Array(values) => {
            names.extend(
                values
                    .iter()
                    .filter_map(|value| value.as_str().map(str::to_owned)),
            );
        }
        _ => {}
    }
    names.retain(|name| !name.is_empty());
    Ok(names)
}

fn security_failure(error: wolfrs_security::SecurityError) -> WolfError {
    WolfError::for_domain(ErrorCode::new(ErrorDomain::Security, 1), error.to_string())
        .with_source(error)
}

fn build_failure(error: wolfrs_build::BuildError) -> WolfError {
    WolfError::for_domain(ErrorCode::new(ErrorDomain::Build, 1), error.to_string())
        .with_source(error)
}

/// Warns when an existing project Cargo configuration also replaces sources.
fn source_override_warnings(root: &Path) -> Vec<String> {
    let mut warnings = Vec::new();
    for relative in [".cargo/config.toml", ".cargo/config"] {
        let path = root.join(relative);
        if let Ok(text) = std::fs::read_to_string(&path)
            && text.contains("replace-with")
        {
            warnings.push(format!(
                "warning: `{}` defines a source replacement; wolfrs offline source replacement takes precedence for this command",
                path.display()
            ));
        }
    }
    warnings
}

/// Runs one Cargo-delegated build command against the hydrated dependency tree.
///
/// The workspace lockfile is regenerated first, dependencies are hydrated and
/// policy-checked, and only then is `cargo` invoked with `--offline` and an
/// isolated source-replacement configuration.
/// Inputs recovered from `Cargo.lock` plus the store for an offline build.
struct LockHydration {
    store: Store,
    hydrated: Vec<HydratedPackage>,
    warnings: Vec<String>,
    sources: Vec<String>,
}

/// Hydrates a build directly from `Cargo.lock` and the store.
///
/// This is the zero-registry path used by `--offline`/`--frozen`: every locked
/// registry package must already be in the store, so no index request or
/// download is needed. Returns `None` when the lockfile is missing, incomplete,
/// or the store has not been hydrated, in which case the caller falls back to
/// normal resolution (which itself reads only the warm index cache offline).
fn hydrate_from_lock(
    root: &Path,
    trust_policy: ConfigTrustPolicy,
    allowlist: &[String],
) -> Result<Option<LockHydration>, WolfError> {
    let path = root.join("Cargo.lock");
    let Some(lock) = Lockfile::load_optional(&path).map_err(WolfError::from)? else {
        return Ok(None);
    };
    let store = Store::open(Store::default_root()).map_err(store_failure)?;
    let engine = TrustPolicyEngine::new(trust_policy).with_allowlist(allowlist.iter().cloned());
    let mut hydrated = Vec::new();
    let mut warnings = Vec::new();
    let mut sources: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for package in &lock.packages {
        let Some(source) = &package.source else {
            continue;
        };
        let Some(checksum) = &package.checksum else {
            return Ok(None);
        };
        let id = PackageId::new(package.name.clone(), package.version.clone());
        if store.manifest(&id).map_err(store_failure)?.is_none() {
            return Ok(None);
        }
        let facts = store_crate_facts(&store, &id)?;
        if let Some(warning) = apply_policy(&engine, &package.name, &package.version, &facts)? {
            warnings.push(warning);
        }
        sources.insert(source.clone());
        hydrated.push(HydratedPackage {
            id,
            checksum: checksum.clone(),
            downloaded: false,
        });
    }
    Ok(Some(LockHydration {
        store,
        hydrated,
        warnings,
        sources: sources.into_iter().collect(),
    }))
}

/// Recreates the vendor tree and its source-replacement configuration.
fn prepare_offline_sources(
    root: &Path,
    store: &Store,
    hydrated: &[HydratedPackage],
    sources: &[String],
) -> Result<Option<PathBuf>, WolfError> {
    if hydrated.is_empty() {
        return Ok(None);
    }
    let directory = vendor_dir(root);
    let packages: Vec<VendorPackage> = hydrated
        .iter()
        .map(|package| {
            VendorPackage::new(
                package.id.name.clone(),
                package.id.version.clone(),
                package.checksum.clone(),
            )
        })
        .collect();
    vendor_tree(store, &directory, &packages).map_err(build_failure)?;
    let config_path = root
        .join("target")
        .join("wolfrs")
        .join("build")
        .join("source-replacement.toml");
    SourceReplacement::new(directory)
        .write(&config_path, sources)
        .map_err(build_failure)?;
    Ok(Some(config_path))
}

/// Runs one Cargo-delegated build command against the hydrated dependency tree.
///
/// The workspace lockfile is regenerated first, dependencies are hydrated and
/// policy-checked, and only then is `cargo` invoked with `--offline` and an
/// isolated source-replacement configuration. When `--offline` is requested and
/// the lockfile plus store are complete, the registry is not consulted at all.
async fn execute_cargo(
    global: &GlobalArgs,
    command: CargoCommand,
    args: &BuildArgs,
) -> Result<CommandOutput, WolfError> {
    let mut cwd = workspace_root(global)?;
    let mut warnings: Vec<String> = Vec::new();
    let mut options = BuildOptions {
        release: args.release,
        target: args.target.clone(),
        packages: args.packages.clone(),
        workspace: args.workspace,
        features: args.features.clone(),
        all_features: args.all_features,
        no_default_features: args.no_default_features,
        jobs: args.jobs,
        allow_dirty: args.allow_dirty,
        offline: true,
        locked: global.locked || global.frozen,
        config: None,
        passthrough: args.passthrough.args.clone(),
    };

    let started = std::time::Instant::now();
    let profile = if args.release { "release" } else { "dev" };

    let mut fell_back = false;
    if command != CargoCommand::Clean {
        progress::phase("🐾", "Resolving", "workspace dependencies");
        match prepare_build(global, &mut options).await {
            Ok(prepared) => {
                cwd = prepared.cwd;
                options.config = prepared.config;
                warnings.extend(prepared.warnings);
                progress::phase("🐾", "Prepared", "offline dependency tree");
            }
            Err(error) if error.code().domain() == ErrorDomain::Resolve => {
                // Cargo permits two versions of one crate in a graph; the
                // native resolver models one version per name. Rather than
                // refuse to build, fall back to Cargo's own resolver so the
                // command still produces output and an artifact. Security and
                // storage failures still fail closed.
                let reason = error.to_string();
                let first = reason
                    .lines()
                    .next()
                    .unwrap_or("dependency resolution failed");
                let summary: String = if first.chars().count() > 160 {
                    format!("{}...", first.chars().take(160).collect::<String>())
                } else {
                    first.to_owned()
                };
                warnings.push(format!("warning: {summary}"));
                warnings.push(
                    "warning: falling back to cargo's resolver; WolfPilot dependency hydration is disabled for this run"
                        .to_owned(),
                );
                options.offline = false;
                options.locked = false;
                options.config = None;
                fell_back = true;
            }
            Err(error) => return Err(error),
        }
    }

    let mut runner = CargoRunner::new(cwd.clone());
    if !fell_back {
        runner = runner.with_env("CARGO_NET_OFFLINE", "true");
    }
    let mut watch = None;
    if schedules_compilation(command) {
        let config = load_config(global)?;
        let invocation = pilot_invocation(&config, args, &cwd)?;
        if !global.quiet {
            warnings.push(invocation.plan.describe());
        }
        for (key, value) in invocation.plan.environment(
            invocation.wrapper.as_deref(),
            &invocation.state_dir,
            invocation.database.as_deref(),
        ) {
            runner = runner.with_env(key, value);
        }
        runner = with_rustflags(runner, &invocation.plan.rustflags);
        // Keep the admission budget current while Cargo runs: the plan is a
        // snapshot, but memory can tighten mid-build.
        watch = Some(pilot::Watch::start(
            &invocation.state_dir,
            pilot::TokenController::resume(
                invocation.plan.profile,
                invocation.plan.jobs,
                invocation.plan.jobs,
            ),
        ));
    }
    let verb = progress_verb(command);
    if command != CargoCommand::Clean {
        progress::phase("⚙", verb, profile);
    }
    let outcome = runner.run(command, &options).map_err(build_failure)?;
    // Stop the sampler before reporting so the budget file does not outlive
    // the build it describes.
    drop(watch);
    if command != CargoCommand::Clean {
        progress::finish(outcome.success, profile, started.elapsed());
    }
    let exit_code = outcome.exit_code(command).as_u8();
    let mut stderr = outcome.stderr;
    for warning in warnings {
        stderr.push_str(&warning);
        stderr.push('\n');
    }
    Ok(CommandOutput {
        stdout: outcome.stdout,
        stderr,
        exit_code,
    })
}

/// Everything one build needs before Cargo is launched.
struct PreparedBuild {
    cwd: PathBuf,
    config: Option<PathBuf>,
    warnings: Vec<String>,
}

/// Resolves, locks, and hydrates dependencies for a Cargo-delegated command.
async fn prepare_build(
    global: &GlobalArgs,
    options: &mut BuildOptions,
) -> Result<PreparedBuild, WolfError> {
    let mut cwd = workspace_root(global)?;
    let mut warnings = Vec::new();
    let trust_policy = effective_trust_policy(global)?;
    let allowlist = trusted_allowlist(global)?;
    let offline = global.offline || global.frozen;

    let locked = if offline {
        hydrate_from_lock(&cwd, trust_policy, &allowlist)?
    } else {
        None
    };
    let (store, hydrated, sources) = match locked {
        Some(lock) => {
            warnings.extend(lock.warnings);
            // The lockfile is authoritative on this path.
            options.locked = true;
            (lock.store, lock.hydrated, lock.sources)
        }
        None => {
            let state = resolve_project(global, None).await?;
            cwd = state.workspace.root.clone();
            let lock_path = lock_path(&state);
            let previous = Lockfile::load_optional(&lock_path).map_err(WolfError::from)?;
            let lock = build_lockfile(&state, previous.as_ref())?;
            // Never replace a complete lock with one that dropped most of the
            // graph: optional/feature edges can still be missing from the
            // native resolution, and losing packages breaks `--locked`.
            if let Some(previous) = &previous
                && lock.packages.len() * 10 < previous.packages.len() * 9
            {
                return Err(resolve_failure(format!(
                    "native resolution produced {} packages but the existing lock has {}",
                    lock.packages.len(),
                    previous.packages.len()
                )));
            }
            commit_lockfile(global, &lock_path, &lock)?;
            let (store, hydrated, policy_warnings) =
                hydrate_dependencies(&state, trust_policy, &allowlist).await?;
            warnings.extend(policy_warnings);
            (store, hydrated, vec![registry_source(&state)])
        }
    };

    let config = prepare_offline_sources(&cwd, &store, &hydrated, &sources)?;
    warnings.extend(source_override_warnings(&cwd));
    Ok(PreparedBuild {
        cwd,
        config,
        warnings,
    })
}

/// Human label for a command's main phase.
fn progress_verb(command: CargoCommand) -> &'static str {
    match command {
        CargoCommand::Build => "Building",
        CargoCommand::Check => "Checking",
        CargoCommand::Run => "Running",
        CargoCommand::Test => "Testing",
        CargoCommand::Bench => "Benchmarking",
        CargoCommand::Doc => "Documenting",
        CargoCommand::Clean => "Cleaning",
        CargoCommand::Fix => "Fixing",
        CargoCommand::Package => "Packaging",
    }
}

/// Returns whether `command` runs a compilation that `WolfPilot` can schedule.
fn schedules_compilation(command: CargoCommand) -> bool {
    matches!(
        command,
        CargoCommand::Build
            | CargoCommand::Check
            | CargoCommand::Run
            | CargoCommand::Test
            | CargoCommand::Bench
            | CargoCommand::Doc
    )
}

/// The scheduler configuration resolved for one build invocation.
struct PilotInvocation {
    plan: PilotPlan,
    wrapper: Option<PathBuf>,
    state_dir: PathBuf,
    database: Option<PathBuf>,
}

/// Resolves the `WolfPilot` plan from configuration, environment, and telemetry.
fn pilot_invocation(
    config: &Config,
    args: &BuildArgs,
    root: &Path,
) -> Result<PilotInvocation, WolfError> {
    let profile = config.resource_profile().map_err(WolfError::from)?;
    let linker = match config
        .get("build.linker")
        .and_then(|entry| entry.value.as_str())
    {
        Some(raw) => {
            pilot::LinkerRequest::parse(raw).map_err(|error| cli_failure(error.to_string()))?
        }
        None => pilot::LinkerRequest::default(),
    };
    let priority = match config
        .get("build.process-priority")
        .and_then(|entry| entry.value.as_str())
    {
        Some(raw) => {
            pilot::ProcessPriority::parse(raw).map_err(|error| cli_failure(error.to_string()))?
        }
        None => pilot::ProcessPriority::default(),
    };
    let explicit_telemetry = config
        .get("telemetry.local")
        .and_then(|entry| entry.value.as_bool());
    // CI logs and shared runners should not accumulate local profiles unless
    // the project explicitly opts in.
    let telemetry = explicit_telemetry.unwrap_or_else(|| !ci_environment());
    let configured = config
        .get("build.wolfpilot")
        .and_then(|entry| entry.value.as_bool())
        .unwrap_or(true);
    let disabled = WrapperEnvironment::from_env().disabled();
    let enabled = configured && !args.no_wolfpilot && !disabled;
    let database = if telemetry && enabled {
        pilot::telemetry_path()
    } else {
        None
    };
    let heavy_crates = database
        .as_ref()
        .and_then(|path| pilot::CrateProfiles::open(path).ok())
        .and_then(|profiles| profiles.heavy_crates(pilot::HEAVY_CRATE_BYTES).ok())
        .unwrap_or(0);
    let request = PilotRequest {
        profile,
        explicit_jobs: args.jobs,
        cores: None,
        cgroup: pilot::CgroupLimits::read(),
        snapshot: pilot::sample_host(),
        heavy_crates,
        linker,
        path_dirs: pilot::path_directories(),
        target_os: std::env::consts::OS.to_owned(),
        telemetry: telemetry && enabled,
        wrapper: enabled,
        priority,
    };
    let plan = pilot::plan(&request);
    let wrapper = if enabled {
        std::env::current_exe().ok()
    } else {
        None
    };
    Ok(PilotInvocation {
        plan,
        wrapper,
        state_dir: root.join("target").join("wolfrs").join("pilot"),
        database,
    })
}

/// Returns whether the process is running in a CI environment.
fn ci_environment() -> bool {
    std::env::var_os("CI").is_some_and(|value| match value.to_str().map(str::trim) {
        Some(text) => !matches!(
            text.to_ascii_lowercase().as_str(),
            "" | "0" | "false" | "no"
        ),
        None => true,
    })
}

/// Appends `WolfPilot` linker flags to any user-provided `RUSTFLAGS`.
fn with_rustflags(runner: CargoRunner, flags: &[String]) -> CargoRunner {
    if flags.is_empty() {
        return runner;
    }
    let mut merged = std::env::var("RUSTFLAGS").unwrap_or_default();
    if !merged.trim().is_empty() {
        merged.push(' ');
    }
    merged.push_str(&flags.join(" "));
    runner.with_env("RUSTFLAGS", merged)
}
