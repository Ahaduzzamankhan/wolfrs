//! Compile-time build metadata embedded in `--version`.

/// Version string printed by `wolfrs --version`.
pub(crate) const VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("WOLFRS_GIT_HASH"),
    " ",
    env!("WOLFRS_BUILD_DATE"),
    " ",
    env!("WOLFRS_TARGET"),
    ")"
);
