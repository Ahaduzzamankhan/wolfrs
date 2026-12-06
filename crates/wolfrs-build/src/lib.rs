//! `wolfrs-build`: Stage 1 Cargo build orchestration and Stage 2 `WolfPilot`.
//!
//! WOLFRS never reimplements the compiler. Instead it hydrates the verified
//! dependency closure from [`wolfrs_store`] into an isolated vendor tree,
//! writes a source-replacement configuration that points Cargo at that tree,
//! and delegates compilation to `cargo --offline`. This crate owns the parts
//! that must be deterministic and testable: the generated configuration, the
//! vendor tree and its checksums, the Cargo argument vector, exit-code
//! mapping, and the [`pilot`] adaptive scheduler that sizes the compiler pool
//! from live memory telemetry.

mod command;
mod error;
mod runner;
mod source;
mod vendor;

pub mod pilot;

pub use command::{BuildOptions, CargoCommand};
pub use error::BuildError;
pub use pilot::{
    HostSnapshot, PilotPlan, PilotRequest, Pressure, WrapperEnvironment, plan as pilot_plan,
    run_wrapper,
};
pub use runner::{CargoOutcome, CargoRunner};
pub use source::SourceReplacement;
pub use vendor::{VendorPackage, VendorReport, vendor, vendor_dir};
