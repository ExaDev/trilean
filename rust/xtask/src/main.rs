//! The `npm <package>` task builds an npm package from the Rust crates, run as `sh scripts/rust.sh xtask npm <package>`: it compiles the package's binding crate to wasm, runs `wasm-bindgen --target web`, and writes the files `wasm-bindgen` does not write. The generator is the `wasm-npm` crate, which every repository that ships a wasm package takes by git revision; this crate holds only what is particular to the packages of this repository.

mod packages;
mod python_stubs;
mod schemas;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use wasm_npm::build::{Layout, Variant, build_npm_package};
use wasm_npm::{Companion, Kind};

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match run(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: &[String]) -> Result<(), String> {
    let rust = rust_directory();
    let root = rust.parent().ok_or("the rust directory has no parent")?;
    match arguments {
        [command, rest @ ..] if command == "schema" => {
            let check = match rest {
                [] => false,
                [flag] if flag == "--check" => true,
                _ => return Err("usage: cargo xtask schema [--check]".to_owned()),
            };
            schemas::write_root_schema(root, check)
        }
        [command, rest @ ..] if command == "python-stubs" => {
            let check = match rest {
                [] => false,
                [flag] if flag == "--check" => true,
                _ => return Err("usage: cargo xtask python-stubs [--check]".to_owned()),
            };
            python_stubs::write_stubs(&rust, check)
        }
        [command, name, rest @ ..] if command == "npm" && rest.len() <= 1 => {
            let variant = match rest {
                [] => None,
                [flag] if flag == "--test-hooks" => Some(Variant::TestHooks),
                [flag] if flag == "--measure" => Some(Variant::Measure),
                _ => {
                    return Err(
                        "usage: cargo xtask npm <package> [--test-hooks | --measure]".to_owned(),
                    );
                }
            };
            let package = packages::named(name).ok_or_else(|| {
                format!(
                    "no package named {name}; the packages are {}",
                    packages::names().join(", ")
                )
            })?;
            let layout = Layout {
                rust: &rust,
                package_directory: &root.join("packages").join(package.name),
                install_command: "sh scripts/rust.sh install-wasm-bindgen",
            };
            let companion: Option<&dyn Companion> = match package.kind {
                Kind::Companion => Some(&schemas::Schemas),
                Kind::Api => None,
            };
            build_npm_package(package, variant, &layout, companion)
        }
        _ => Err(
            "usage: cargo xtask <npm <package> [--test-hooks | --measure] | schema [--check] | python-stubs [--check]>"
                .to_owned(),
        ),
    }
}

/// The repository's `rust` directory, which this crate sits in.
fn rust_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}
