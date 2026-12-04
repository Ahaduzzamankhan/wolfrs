//! Command dispatch.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value as JsonValue, json};
use wolfrs_config::{
    CONFIG_IO, Config, ConfigError, ConfigLoader, ResourceProfile as ConfigResourceProfile,
    TrustPolicy as ConfigTrustPolicy, parse_value, project_config_path, remove_value,
    render_toml_value, set_value,
};
use wolfrs_core::{ErrorCode, ErrorDomain, REDACTED, WolfError, is_sensitive_key};
use wolfrs_diagnostics::{MessageFormat, SCHEMA_VERSION};
use wolfrs_manifest::{
    ScaffoldOptions, ScaffoldResult, find_project_root, init as scaffold_init, new as scaffold_new,
};
use wolfrs_registry::{RegistryBackend, SparseHttpRegistry};

use crate::cli::{
    Cli, Command, ConfigArgs, ConfigCommand, ConfigFormat, GlobalArgs, InfoArgs, MetadataArgs,
    OutputFormat, ResourceProfile, SearchArgs, TreeArgs, TrustPolicyArg,
};

/// Text produced by a completed command.
///
/// Dispatch never writes to process streams directly. It returns the exact
/// stdout/stderr text so the process boundary can handle broken pipes and tests
/// can inspect both streams without global terminal state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOutput {
    /// Command data or NDJSON success events.
    pub stdout: String,
    /// Human-oriented status messages.
    pub stderr: String,
}

impl CommandOutput {
    fn status(message: &str, format: MessageFormat) -> Self {
        match format {
            MessageFormat::Human => Self {
                stdout: String::new(),
                stderr: format!("{message}\n"),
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
        "net.offline" | "net.locked" => {
            if value.as_bool().is_none() {
                return Err(ConfigError::InvalidValue {
                    key: key.to_owned(),
                    reason: "expected `true` or `false`".to_owned(),
                });
            }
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
