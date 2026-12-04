//! Cargo sparse index protocol helpers: routing, `config.json`, and index lines.

use semver::Version;
use serde::Deserialize;
use url::Url;
use wolfrs_core::PackageName;

use crate::error::RegistryError;
use crate::model::{DEFAULT_API_BASE, IndexVersion, RegistryConfig};

/// Maximum accepted size of a single index line.
pub const MAX_INDEX_LINE_BYTES: u64 = 1_048_576;
/// Maximum accepted size of a complete index response.
pub const MAX_INDEX_BODY_BYTES: u64 = 33_554_432;

/// Normalizes a sparse index URL into the HTTP URL used for requests.
pub fn http_index_url(url: &str) -> Result<String, RegistryError> {
    let stripped = url.strip_prefix("sparse+").unwrap_or(url);
    let trimmed = stripped.trim_end_matches('/');
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return Err(RegistryError::InvalidIndex {
            name: "registry index".to_owned(),
            reason: format!("index URL `{url}` must use https:// or sparse+https://"),
        });
    }
    Ok(trimmed.to_owned())
}

/// Enforces the HTTPS-only policy, with an explicit localhost test exception.
pub fn validate_index_url(url: &str, allow_insecure_local: bool) -> Result<(), RegistryError> {
    let http = http_index_url(url)?;
    if http.starts_with("https://") {
        return Ok(());
    }
    if !allow_insecure_local {
        return Err(RegistryError::InsecureTransport { url: http });
    }
    let parsed = Url::parse(&http).map_err(|source| RegistryError::InvalidIndex {
        name: "registry index".to_owned(),
        reason: source.to_string(),
    })?;
    let host = parsed.host_str().unwrap_or_default();
    if matches!(host, "localhost" | "127.0.0.1" | "[::1]") {
        Ok(())
    } else {
        Err(RegistryError::InsecureTransport { url: http })
    }
}

/// Returns a deterministic, filesystem-safe cache key for an index URL.
#[must_use]
pub fn cache_key(index_url: &str) -> String {
    let trimmed = index_url
        .trim_end_matches('/')
        .strip_prefix("sparse+")
        .unwrap_or(index_url.trim_end_matches('/'));
    let sanitized: String = trimmed
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '-'
            }
        })
        .collect();
    if sanitized.is_empty() {
        "registry".to_owned()
    } else {
        sanitized
    }
}

/// Returns the sparse-index path for a crate name.
pub fn crate_index_path(name: &str) -> Result<String, RegistryError> {
    let package =
        PackageName::new(name.to_owned()).map_err(|source| RegistryError::InvalidIndex {
            name: name.to_owned(),
            reason: source.to_string(),
        })?;
    let lower = package.as_str().to_ascii_lowercase();
    match lower.len() {
        1 => Ok(format!("1/{lower}")),
        2 => Ok(format!("2/{lower}")),
        3 => Ok(format!("3/{0}/{lower}", &lower[0..1])),
        _ => Ok(format!("{0}/{1}/{lower}", &lower[0..2], &lower[2..4])),
    }
}

#[derive(Debug, Deserialize)]
struct RawRegistryConfig {
    #[serde(default)]
    dl: Option<String>,
    #[serde(default)]
    api: Option<String>,
    #[serde(rename = "auth-required", default)]
    auth_required: bool,
}

fn origin(base_url: &str) -> Result<String, RegistryError> {
    let parsed =
        Url::parse(&http_index_url(base_url)?).map_err(|source| RegistryError::InvalidIndex {
            name: "registry index".to_owned(),
            reason: source.to_string(),
        })?;
    let origin = parsed.origin().ascii_serialization();
    Ok(origin.trim_end_matches('/').to_owned())
}

/// Parses a sparse `config.json` and resolves its URL templates.
pub fn parse_config_json(body: &[u8], base_url: &str) -> Result<RegistryConfig, RegistryError> {
    let raw: RawRegistryConfig =
        serde_json::from_slice(body).map_err(|source| RegistryError::InvalidIndex {
            name: "config.json".to_owned(),
            reason: source.to_string(),
        })?;
    let base_origin = origin(base_url)?;
    let default_dl = format!("{base_origin}/{{crate}}/{{version}}/download");

    let dl_template = match raw.dl {
        Some(template)
            if template.contains("{crate}")
                || template.contains("{version}")
                || template.contains("{sha256-checksum}") =>
        {
            if template.starts_with("http://") || template.starts_with("https://") {
                template
            } else if template.starts_with('/') {
                format!("{base_origin}{template}")
            } else {
                format!("{base_origin}/{template}")
            }
        }
        Some(template) => {
            let prefix = template.trim_end_matches('/');
            let prefix = if prefix.starts_with("http://") || prefix.starts_with("https://") {
                prefix.to_owned()
            } else if prefix.starts_with('/') {
                format!("{base_origin}{prefix}")
            } else {
                format!("{base_origin}/{prefix}")
            };
            format!("{prefix}/{{crate}}/{{version}}/download")
        }
        None => default_dl,
    };

    let api_base = match raw.api {
        Some(api) if api.starts_with("http://") || api.starts_with("https://") => {
            api.trim_end_matches('/').to_owned()
        }
        Some(api) if api.starts_with('/') => format!("{base_origin}{}", api.trim_end_matches('/')),
        Some(api) => format!("{base_origin}/{}", api.trim_end_matches('/')),
        None => DEFAULT_API_BASE.to_owned(),
    };

    Ok(RegistryConfig {
        dl_template,
        api_base,
        auth_required: raw.auth_required,
    })
}

/// Expands a `dl` template for one crate version.
pub fn expand_dl_template(
    template: &str,
    name: &str,
    version: &str,
    checksum: &str,
) -> Result<String, RegistryError> {
    let version = Version::parse(version).map_err(|source| RegistryError::InvalidIndex {
        name: name.to_owned(),
        reason: format!("invalid version `{version}`: {source}"),
    })?;
    let version = version.to_string();
    let expanded = if template.contains("{crate}") || template.contains("{version}") {
        template.to_owned()
    } else {
        format!(
            "{}/{{crate}}/{{version}}/download",
            template.trim_end_matches('/')
        )
    };
    let lower = name.to_ascii_lowercase();
    let prefix = lower.chars().take(2).collect::<String>();
    let rendered = expanded
        .replace("{crate}", name)
        .replace("{version}", &version)
        .replace("{prefix}", &name.chars().take(2).collect::<String>())
        .replace("{lowerprefix}", &prefix)
        .replace("{sha256-checksum}", checksum);
    if !rendered.starts_with("https://") && !rendered.starts_with("http://") {
        return Err(RegistryError::InvalidIndex {
            name: name.to_owned(),
            reason: format!("download template produced a non-absolute URL `{rendered}`"),
        });
    }
    Ok(rendered)
}

/// Parses and validates one sparse index line.
pub fn parse_index_line(line: &str, expected_name: &str) -> Result<IndexVersion, RegistryError> {
    if line.len() as u64 > MAX_INDEX_LINE_BYTES {
        return Err(RegistryError::InvalidIndex {
            name: expected_name.to_owned(),
            reason: "index line exceeds the safety limit".to_owned(),
        });
    }
    let entry: IndexVersion =
        serde_json::from_str(line).map_err(|source| RegistryError::InvalidIndex {
            name: expected_name.to_owned(),
            reason: source.to_string(),
        })?;
    if !entry.name.eq_ignore_ascii_case(expected_name) {
        return Err(RegistryError::InvalidIndex {
            name: expected_name.to_owned(),
            reason: format!("index line describes a different crate `{}`", entry.name),
        });
    }
    Version::parse(&entry.vers).map_err(|source| RegistryError::InvalidIndex {
        name: expected_name.to_owned(),
        reason: format!("invalid version `{}`: {source}", entry.vers),
    })?;
    if entry.cksum.len() != 64 || !entry.cksum.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(RegistryError::InvalidIndex {
            name: expected_name.to_owned(),
            reason: "checksum must be 64 hexadecimal characters".to_owned(),
        });
    }
    if entry.v.is_some_and(|version| version > 2) {
        return Err(RegistryError::InvalidIndex {
            name: expected_name.to_owned(),
            reason: format!("unsupported index schema version {:?}", entry.v),
        });
    }
    Ok(entry)
}

/// Parses a complete sparse index response.
pub fn parse_index(body: &[u8], name: &str) -> Result<Vec<IndexVersion>, RegistryError> {
    if body.len() as u64 > MAX_INDEX_BODY_BYTES {
        return Err(RegistryError::InvalidIndex {
            name: name.to_owned(),
            reason: "index response exceeds the safety limit".to_owned(),
        });
    }
    let text = std::str::from_utf8(body).map_err(|source| RegistryError::InvalidIndex {
        name: name.to_owned(),
        reason: format!("index response is not UTF-8: {source}"),
    })?;
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| parse_index_line(line.trim(), name))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHECKSUM: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn prefix_routing_covers_all_name_lengths() {
        assert_eq!(crate_index_path("a").expect("one char"), "1/a");
        assert_eq!(crate_index_path("ab").expect("two chars"), "2/ab");
        assert_eq!(crate_index_path("abc").expect("three chars"), "3/a/abc");
        assert_eq!(crate_index_path("serde").expect("long name"), "se/rd/serde");
        assert_eq!(
            crate_index_path("MyCrate").expect("mixed case"),
            "my/cr/mycrate"
        );
        assert!(crate_index_path("not a name").is_err());
    }

    #[test]
    fn config_json_templates_are_resolved() {
        let body = br#"{"dl":"https://static.crates.io/crates/{crate}/{crate}-{version}.crate","api":"https://crates.io","auth-required":false}"#;
        let config = parse_config_json(body, "https://index.crates.io").expect("config");
        assert_eq!(
            config
                .download_url("serde", "1.0.200", CHECKSUM)
                .expect("download url"),
            "https://static.crates.io/crates/serde/serde-1.0.200.crate"
        );
        assert_eq!(config.api_base, "https://crates.io");
        assert!(!config.auth_required);

        let relative = br#"{"dl":"/blobs/{crate}/{version}/{sha256-checksum}"}"#;
        let config = parse_config_json(relative, "https://index.example.test/").expect("config");
        assert_eq!(
            config
                .download_url("Any", "2.0.0", CHECKSUM)
                .expect("download url"),
            format!("https://index.example.test/blobs/Any/2.0.0/{CHECKSUM}")
        );

        let no_markers = br#"{"dl":"/downloads"}"#;
        let config = parse_config_json(no_markers, "https://index.example.test").expect("config");
        assert_eq!(
            config
                .download_url("serde", "1.0.0", CHECKSUM)
                .expect("download url"),
            "https://index.example.test/downloads/serde/1.0.0/download"
        );
    }

    #[test]
    fn templates_expand_prefix_and_lowercase_prefix() {
        let config = RegistryConfig {
            dl_template:
                "https://cdn.test/{prefix}/{lowerprefix}/{crate}/{version}/{sha256-checksum}"
                    .to_owned(),
            api_base: "https://crates.io".to_owned(),
            auth_required: false,
        };
        assert_eq!(
            config
                .download_url("AbCd", "1.2.3", CHECKSUM)
                .expect("download url"),
            format!("https://cdn.test/Ab/ab/AbCd/1.2.3/{CHECKSUM}")
        );
    }

    #[test]
    fn index_lines_are_parsed_and_validated() {
        let line = format!(
            r#"{{"name":"serde","vers":"1.0.200","deps":[],"cksum":"{CHECKSUM}","features":{{}},features2:{{}},"yanked":false,"links":null,"rust_version":"1.31"}}"#
        )
        .replace("features2:{}", "\"features2\":{}");
        let versions = parse_index(line.as_bytes(), "serde").expect("index");
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].vers, "1.0.200");
        assert_eq!(versions[0].rust_version.as_deref(), Some("1.31"));
        assert!(versions[0].effective_features().is_empty());

        let wrong_name = format!(
            r#"{{"name":"other","vers":"1.0.0","deps":[],"cksum":"{CHECKSUM}","yanked":false}}"#
        );
        assert!(parse_index(wrong_name.as_bytes(), "serde").is_err());

        let bad_checksum =
            r#"{"name":"serde","vers":"1.0.0","deps":[],"cksum":"short","yanked":false}"#;
        assert!(parse_index(bad_checksum.as_bytes(), "serde").is_err());
    }

    #[test]
    fn oversized_index_lines_are_rejected() {
        let oversized = "x".repeat(MAX_INDEX_LINE_BYTES as usize + 1);
        assert!(parse_index_line(&oversized, "serde").is_err());
    }

    #[test]
    fn insecure_transport_requires_explicit_localhost_opt_in() {
        assert!(validate_index_url("https://index.crates.io/", false).is_ok());
        assert!(validate_index_url("sparse+https://index.crates.io/", false).is_ok());
        assert!(validate_index_url("http://127.0.0.1:8080", false).is_err());
        assert!(validate_index_url("http://127.0.0.1:8080", true).is_ok());
        assert!(validate_index_url("http://example.test", true).is_err());
    }
}
