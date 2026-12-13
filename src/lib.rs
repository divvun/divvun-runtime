//! Divvun Runtime runs language processing pipelines: spell checking,
//! grammar checking, text-to-speech and the like, each a graph of commands
//! that a bundle defines and supplies the models for.
//!
//! A pipeline is written in TypeScript against the API [`ts`] generates,
//! and bundled with its models into a `.drb` archive by the
//! `divvun-runtime` CLI. An app loads the bundle, starts its pipeline, and
//! runs text through it:
//!
//! ```no_run
//! use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
//! use futures_util::StreamExt;
//!
//! # async fn run() -> Result<(), Box<dyn std::error::Error>> {
//! let bundle = Bundle::from_bundle("se.drb").await?;
//! let pipeline = bundle.create(serde_json::json!({})).await?;
//! let mut output = pipeline
//!     .forward(PipelineValue::String("Mun leat dás.".into()))
//!     .await;
//! while let Some(value) = output.next().await {
//!     println!("{}", value?);
//! }
//! # Ok(())
//! # }
//! ```
//!
//! - [`bundle`] loads bundles, and [`bundle::Bundle::create`] starts a
//!   pipeline, a [`ast::PipelineHandle`].
//! - [`ast`] is the pipeline definition a bundle's `pipeline.json` holds,
//!   and the running pipeline.
//! - [`modules`] holds the commands pipelines are built from, one module
//!   per feature: `mod-hfst`, `mod-cg3`, `mod-divvun`, `mod-speech`,
//!   `mod-ssml` and `mod-jq`, all of them under `all-mods`.
//! - The `fs` feature loads bundles from the file system; without it, as on
//!   `wasm32-unknown-unknown`, a bundle loads from its bytes in memory.
//! - The `ffi` feature adds the C ABI, `ffi`, that the Swift and Java
//!   bindings call.

#![warn(missing_docs)]

pub mod ast;
pub mod bundle;
pub mod modules;
pub mod ts;
pub mod util;

#[cfg(feature = "ffi")]
pub mod ffi;

/// What `vergen` recorded about this build: its date, Cargo's profile,
/// features and target, the compiler, and the git checkout it was built
/// from. `divvun-runtime -VV` prints it.
#[derive(Debug)]
#[allow(dead_code)] // used in cli
pub struct VersionInfo {
    build_date: &'static str,
    build_timestamp: &'static str,
    cargo_debug: &'static str,
    cargo_features: &'static str,
    cargo_opt_level: &'static str,
    cargo_target_triple: &'static str,
    cargo_dependencies: &'static str,
    rustc_channel: &'static str,
    rustc_commit_date: &'static str,
    rustc_commit_hash: &'static str,
    rustc_host_triple: &'static str,
    rustc_llvm_version: &'static str,
    rustc_semver: &'static str,
    git_branch: &'static str,
    git_commit_author_email: &'static str,
    git_commit_author_name: &'static str,
    git_commit_count: &'static str,
    git_commit_date: &'static str,
    git_commit_message: &'static str,
    git_commit_timestamp: &'static str,
    git_describe: &'static str,
}

/// This build's [`VersionInfo`].
pub const VERSION_INFO: VersionInfo = VersionInfo {
    build_date: env!("VERGEN_BUILD_DATE"),
    build_timestamp: env!("VERGEN_BUILD_TIMESTAMP"),
    cargo_debug: env!("VERGEN_CARGO_DEBUG"),
    cargo_features: env!("VERGEN_CARGO_FEATURES"),
    cargo_opt_level: env!("VERGEN_CARGO_OPT_LEVEL"),
    cargo_target_triple: env!("VERGEN_CARGO_TARGET_TRIPLE"),
    cargo_dependencies: env!("VERGEN_CARGO_DEPENDENCIES"),
    rustc_channel: env!("VERGEN_RUSTC_CHANNEL"),
    rustc_commit_date: env!("VERGEN_RUSTC_COMMIT_DATE"),
    rustc_commit_hash: env!("VERGEN_RUSTC_COMMIT_HASH"),
    rustc_host_triple: env!("VERGEN_RUSTC_HOST_TRIPLE"),
    rustc_llvm_version: env!("VERGEN_RUSTC_LLVM_VERSION"),
    rustc_semver: env!("VERGEN_RUSTC_SEMVER"),
    git_branch: env!("VERGEN_GIT_BRANCH"),
    git_commit_author_email: env!("VERGEN_GIT_COMMIT_AUTHOR_EMAIL"),
    git_commit_author_name: env!("VERGEN_GIT_COMMIT_AUTHOR_NAME"),
    git_commit_count: env!("VERGEN_GIT_COMMIT_COUNT"),
    git_commit_date: env!("VERGEN_GIT_COMMIT_DATE"),
    git_commit_message: env!("VERGEN_GIT_COMMIT_MESSAGE"),
    git_commit_timestamp: env!("VERGEN_GIT_COMMIT_TIMESTAMP"),
    git_describe: env!("VERGEN_GIT_DESCRIBE"),
};

/// "Divvun Runtime v0.4.0 (2026-10-07, e59bb6e)": the version, the build date
/// and the short git revision, with -dirty when the tree had local changes.
pub fn version_line() -> String {
    let sha = env!("VERGEN_GIT_SHA");
    let rev = &sha[..sha.len().min(7)];
    let dirty = if env!("VERGEN_GIT_DIRTY") == "true" {
        "-dirty"
    } else {
        ""
    };
    format!(
        "Divvun Runtime v{} ({}, {rev}{dirty})",
        env!("CARGO_PKG_VERSION"),
        env!("VERGEN_BUILD_DATE")
    )
}

/// Prints [`version_line`], and with `verbose` every field of
/// [`VERSION_INFO`] too.
pub fn print_version(verbose: bool) {
    println!("{}", version_line());
    if verbose {
        println!("{:#?}", VERSION_INFO);
    }
}

/// Prints every module this build has, with its commands.
pub fn print_modules() {
    for module in modules::get_modules().iter() {
        println!("{}", module);
    }
}
