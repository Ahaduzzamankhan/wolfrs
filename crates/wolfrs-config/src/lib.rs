//! Cargo-compatible hierarchical configuration for WOLFRS.
//!
//! Configuration is merged from lowest to highest precedence:
//! built-in defaults, `$CARGO_HOME/config.toml`, `$WOLFRS_HOME/config.toml`,
//! project `.cargo/config.toml` / `.wolfrs/config.toml` files from the
//! workspace root down to the current directory, `CARGO_*` / `WOLFRS_*`
//! environment variables, and finally explicit command-line overrides.
//!
//! The crate performs no terminal output. Callers inspect [`Config`] and render
//! values themselves.

pub mod edit;
pub mod error;
pub mod loader;
pub mod model;

use std::path::{Path, PathBuf};

pub use edit::{remove_value, set_value};
pub use error::{CONFIG_IO, ConfigError, INVALID_KEY, INVALID_VALUE, MISSING_KEY, NOT_A_TABLE};
pub use loader::{ConfigLoader, ConfigOverride, parse_value};
pub use model::{
    Config, ConfigEntry, ConfigOrigin, IgnoredOverride, MAX_KEY_BYTES, MAX_KEY_SEGMENTS,
    ResourceProfile, TrustPolicy, render_toml_value, validate_key,
};

/// Returns the project-local WOLFRS configuration path for a workspace root.
#[must_use]
pub fn project_config_path(root: &Path) -> PathBuf {
    root.join(".wolfrs").join("config.toml")
}

/// Returns the user-global WOLFRS configuration path for a home directory.
#[must_use]
pub fn user_config_path(home: &Path) -> PathBuf {
    home.join("config.toml")
}
