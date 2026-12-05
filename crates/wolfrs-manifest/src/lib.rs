//! Cargo-compatible manifest parsing, workspace discovery, editing, and
//! project scaffolding.
//!
//! The crate separates read-only parsing ([`Manifest`]) from comment-preserving
//! mutation ([`ManifestEditor`]) so callers cannot accidentally rewrite a
//! manifest while inspecting it. Workspace discovery resolves globs, exclusions,
//! `[workspace.package]`, `[workspace.dependencies]`, and `[workspace.lints]`
//! before exposing per-member metadata.

pub mod editor;
pub mod error;
pub mod lock;
pub mod model;
pub mod parse;
pub mod scaffold;
pub mod workspace;

pub use editor::{DependencyTable, ManifestEditor};
pub use error::{
    INVALID_FEATURE, INVALID_MANIFEST, MANIFEST_EDIT, MANIFEST_IO, ManifestError, SCAFFOLD_ERROR,
    WORKSPACE_ERROR,
};
pub use lock::{
    CRATES_IO_SOURCE, LockedPackage, Lockfile, SUPPORTED_LOCK_VERSIONS, dependency_string,
    normalize_source,
};
pub use model::{
    Dependency, Edition, Inheritable, Lints, Manifest, Package, Publish, Readme, Resolver, Target,
    TargetDependencies, WorkspacePackage, WorkspaceSection,
};
pub use parse::MAX_MANIFEST_BYTES;
pub use scaffold::{
    DEFAULT_PACKAGE_VERSION, PackageKind, ScaffoldOptions, ScaffoldResult, Vcs, init, new,
};
pub use workspace::{
    ResolvedMember, ResolvedPackage, Workspace, WorkspaceOptions, find_project_root,
};
