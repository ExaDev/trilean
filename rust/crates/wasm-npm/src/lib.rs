//! The package generator for a wasm npm package, shared by every repository that ships one.
//!
//! A repository's `xtask` describes each of its packages as a [`Package`] and calls [`build::build_npm_package`], which compiles the binding crate to wasm, runs `wasm-bindgen`, writes the files `wasm-bindgen` does not write and checks the package's manifest against them. The crate depends on the standard library only, so a repository takes it by git revision without taking a dependency tree.

pub mod build;
pub mod generate;
mod package;

pub use package::{Companion, Kind, Package};
