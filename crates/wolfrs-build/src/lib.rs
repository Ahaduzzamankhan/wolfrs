//! `wolfrs-build`: Stage 1 Cargo build orchestration.
//!
//! WOLFRS never reimplements the compiler in the MVP. Instead it hydrates the
//! verified dependency closure from [`wolfrs_store`] into an isolated vendor
//! tree, writes a source-replacement configuration that points Cargo at that
//! tree, and delegates compilation to `cargo --offline`. This module owns the
//! parts that must be deterministic and testable: the generated configuration,
//! the vendor tree and its checksums, the Cargo argument vector, and exit-code
//! mapping.

mod command;
mod error;
mod runner;
mod source;
mod vendor;

pub use command::{BuildOptions, CargoCommand};
pub use error::BuildError;
pub use runner::{CargoOutcome, CargoRunner};
pub use source::SourceReplacement;
pub use vendor::{VendorPackage, VendorReport, vendor, vendor_dir};
