//! Builds an npm package from a binding crate: compiles it to wasm, runs `wasm-bindgen --target web`, writes the files `wasm-bindgen` does not write, and checks the package's manifest against the files written.
//!
//! Every file of the output directory is written here, so the set of files is known, and the package's `exports` and `imports` are checked against it: a path they name that was not written, or a written entry point they leave out, is an error.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::generate;
use crate::package::{Companion, Kind, Package};

fn command_output(command: &mut Command) -> Result<String, String> {
    let output = command
        .output()
        .map_err(|error| format!("could not run {command:?}: {error}"))?;
    if !output.status.success() {
        return Err(format!("{command:?} failed with {}", output.status));
    }
    String::from_utf8(output.stdout).map_err(|error| error.to_string())
}

fn run_checked(command: &mut Command) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|error| format!("could not run {command:?}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{command:?} failed with {status}"))
    }
}

/// The version `Cargo.lock` pins for a crate, which the `wasm-bindgen` command line tool must equal: the tool and the library it generates glue for are released together and refuse to work across versions.
fn locked_version(lock: &str, crate_name: &str) -> Option<String> {
    let mut lines = lock.lines();
    while let Some(line) = lines.next() {
        if line == format!("name = \"{crate_name}\"") {
            let version = lines.next()?.strip_prefix("version = \"")?;
            return Some(version.strip_suffix('"')?.to_owned());
        }
    }
    None
}

fn target_directory(rust: &Path) -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| rust.join("target"), PathBuf::from)
}

/// Where a repository keeps what the build reads and writes.
pub struct Layout<'a> {
    /// The directory of the Cargo workspace, which holds `Cargo.lock`.
    pub rust: &'a Path,
    /// The directory of the package being built, which holds its `package.json` and receives its output directory: `packages/<name>` in a repository of several packages, the repository root in one of a single package.
    pub package_directory: &'a Path,
    /// The command that installs the `wasm-bindgen` command line tool at the version `Cargo.lock` pins, named in the error when the tool is missing or at another version.
    pub install_command: &'a str,
}

/// A build of a package that is not the one that is published.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// `dist-test`: the same files from a build of the binding crate with its `test-hooks` feature on, which adds what only the tests of the binding call (a deliberate panic).
    TestHooks,
    /// `measure`: the glue and the module alone, from a build with the package's `measure_cfg` set, which lifts the limits on what the module reads so that a test can find the depth at which a host's stack gives out. It has no entry point and no manifest, and the package's `files` do not name it.
    Measure,
}

/// Builds the package's `dist`, or the variant asked for, none of which is published.
///
/// # Errors
/// A message naming the step that failed: the variant is not one the package has, `wasm-bindgen` is missing or at another version than `Cargo.lock` pins, a command fails, or the manifest names a file the build did not write.
pub fn build_npm_package(
    package: &Package<'_>,
    variant: Option<Variant>,
    layout: &Layout<'_>,
    companion: Option<&dyn Companion>,
) -> Result<(), String> {
    let test_hooks = variant == Some(Variant::TestHooks);
    let measure = variant == Some(Variant::Measure);
    let rust = layout.rust;
    let package_directory = layout.package_directory.to_path_buf();
    if test_hooks && package.kind != Kind::Api {
        return Err(format!(
            "{} has no copy for the tests of its binding, which only a package whose entry point is the binding's API has",
            package.name
        ));
    }
    if measure && package.measure_cfg.is_none() {
        return Err(format!(
            "{} has no build with its limits lifted, which only a package that names its configuration flag has",
            package.name
        ));
    }
    let out_name = if test_hooks {
        "dist-test".to_owned()
    } else if measure {
        "measure".to_owned()
    } else {
        package.out_dir.to_owned()
    };
    let dist = package_directory.join(&out_name);

    let lock = fs::read_to_string(rust.join("Cargo.lock")).map_err(|error| error.to_string())?;
    let wanted =
        locked_version(&lock, "wasm-bindgen").ok_or("Cargo.lock does not pin wasm-bindgen")?;
    let found = command_output(Command::new("wasm-bindgen").arg("--version"))
        .map_err(|error| format!("{error}; install it with `{}`", layout.install_command))?;
    if found.trim() != format!("wasm-bindgen {wanted}") {
        return Err(format!(
            "the wasm-bindgen command is `{}`, and Cargo.lock pins {wanted}; install it with `{}`",
            found.trim(),
            layout.install_command
        ));
    }

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let measure_target = rust.join("target/measure");
    run_checked(
        Command::new(cargo)
            .current_dir(rust)
            .envs(if let (true, Some(cfg)) = (measure, package.measure_cfg) {
                vec![
                    ("RUSTFLAGS", format!("--cfg {cfg}")),
                    ("CARGO_TARGET_DIR", measure_target.display().to_string()),
                ]
            } else {
                Vec::new()
            })
            .args(["build", "--locked", "--package", package.binding])
            .args(["--target", "wasm32-unknown-unknown", "--release"])
            .args(if test_hooks {
                vec!["--features", "test-hooks"]
            } else {
                Vec::new()
            }),
    )?;

    if dist.exists() {
        fs::remove_dir_all(&dist).map_err(|error| error.to_string())?;
    }
    fs::create_dir_all(&dist).map_err(|error| error.to_string())?;
    let module = if measure {
        measure_target
    } else {
        target_directory(rust)
    }
    .join("wasm32-unknown-unknown/release")
    .join(format!("{}.wasm", package.binding.replace('-', "_")));
    run_checked(
        Command::new("wasm-bindgen")
            // The generated module does not locate the `.wasm` file itself: each `#init` module says where the module is, and a bundler that follows `new URL(..., import.meta.url)` in the generated glue as well as in `init.browser.js` fails in module concatenation (webpack, production).
            .args(["--target", "web", "--omit-default-module-path"])
            .args(["--out-name", package.glue, "--out-dir"])
            .arg(&dist)
            .arg(module),
    )?;
    // The declarations of the module's raw exports are of no use beside the declarations of the glue.
    let raw_declarations = dist.join(format!("{}_bg.wasm.d.ts", package.glue));
    if raw_declarations.exists() {
        fs::remove_file(raw_declarations).map_err(|error| error.to_string())?;
    }

    if measure {
        println!(
            "built {}/{out_name}: the glue and the module",
            package_directory.display()
        );
        return Ok(());
    }
    let written = generate::write_support_files(package, &dist, test_hooks)?;
    match (package.kind, companion) {
        (Kind::Companion, Some(companion)) => companion.write(package, &dist)?,
        (Kind::Companion, None) => {
            return Err(format!(
                "{} is a companion package and was given no companion to write its own files",
                package.name
            ));
        }
        (Kind::Api, _) => {}
    }
    if !test_hooks {
        check_package_manifest(
            &package_directory.join("package.json"),
            package.out_dir,
            &written,
        )?;
    }
    for (name, bytes) in &written.sizes {
        println!(
            "  {name}: {} bytes, {} gzipped at level 9",
            bytes,
            gzip_size(&dist.join(name))?
        );
    }
    println!(
        "built {}/{out_name}: {}",
        package_directory.display(),
        written
            .entry_points
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    );
    Ok(())
}

/// The size of a file gzipped at level 9, by the `gzip` command, which the hosts and the CI runners have.
fn gzip_size(path: &Path) -> Result<usize, String> {
    let output = Command::new("gzip")
        .args(["-9", "-c"])
        .arg(path)
        .output()
        .map_err(|error| format!("could not run gzip: {error}"))?;
    if !output.status.success() {
        return Err(format!("gzip failed on {}", path.display()));
    }
    Ok(output.stdout.len())
}

/// The `./<out_dir>/...` paths a package manifest names, in `exports`, `imports` and everywhere else it can.
fn dist_paths(manifest: &str, out_dir: &str) -> BTreeSet<String> {
    let mut paths = BTreeSet::new();
    let mut rest = manifest;
    let prefix = format!("\"./{out_dir}/");
    while let Some(start) = rest.find(&prefix) {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else { break };
        paths.insert(after[..end].to_owned());
        rest = &after[end + 1..];
    }
    paths
}

/// Checks that the manifest names exactly the entry points that were written: every path it names exists, and every entry point that was written is named.
fn check_package_manifest(
    path: &Path,
    out_dir: &str,
    written: &generate::Written,
) -> Result<(), String> {
    let manifest =
        fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    // `sideEffects` is a promise to every bundler about which modules may be dropped when nothing they export is used. The entry point has effects (it starts the module and registers the error classes), so a list that leaves it out, which is the mistake that is easy to make, makes a bundler drop them and the first call fail. No list is written, and a false one cannot be added.
    if manifest.contains("\"sideEffects\"") {
        return Err(format!(
            "{} has a sideEffects field; the entry point has effects, and a bundler that is told otherwise drops them",
            path.display()
        ));
    }
    let named = dist_paths(&manifest, out_dir);
    let wanted: BTreeSet<String> = written
        .entry_points
        .iter()
        .map(|file| format!("./{out_dir}/{file}"))
        .collect();
    if named == wanted {
        return Ok(());
    }
    Err(format!(
        "{} names {named:?} under {out_dir}, and the build wrote the entry points {wanted:?}",
        path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_locked_version_is_the_line_after_the_crate_name() {
        let lock = "[[package]]\nname = \"wasm-bindgen\"\nversion = \"0.2.5\"\n\n[[package]]\nname = \"wasm-bindgen-macro\"\nversion = \"9.9.9\"\n";
        assert_eq!(
            locked_version(lock, "wasm-bindgen").as_deref(),
            Some("0.2.5")
        );
        assert_eq!(
            locked_version(lock, "wasm-bindgen-macro").as_deref(),
            Some("9.9.9")
        );
        assert_eq!(locked_version(lock, "absent"), None);
    }

    #[test]
    fn dist_paths_finds_every_dist_path_whatever_key_names_it() {
        let manifest = r##"{ "types": "./dist/index.d.ts", "imports": { "#init": { "node": "./dist/init.node.js" } }, "files": ["dist"], "x": "./src/a.js" }"##;
        assert_eq!(
            dist_paths(manifest, "dist").into_iter().collect::<Vec<_>>(),
            ["./dist/index.d.ts", "./dist/init.node.js"]
        );
    }

    #[test]
    fn a_manifest_that_names_a_path_nothing_wrote_or_leaves_one_out_is_refused() {
        let dir = std::env::temp_dir().join(format!("xtask-test-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("temporary directory");
        let manifest = dir.join("package.json");
        let written = generate::Written {
            entry_points: ["index.js", "init.node.js"].map(str::to_owned).into(),
            sizes: Vec::new(),
        };
        fs::write(
            &manifest,
            r#"{ "a": "./dist/index.js", "b": "./dist/init.node.js" }"#,
        )
        .expect("write");
        assert!(check_package_manifest(&manifest, "dist", &written).is_ok());
        fs::write(&manifest, r#"{ "a": "./dist/index.js" }"#).expect("write");
        assert!(check_package_manifest(&manifest, "dist", &written).is_err());
        fs::write(
            &manifest,
            r#"{ "a": "./dist/index.js", "b": "./dist/init.node.js", "c": "./dist/other.js" }"#,
        )
        .expect("write");
        assert!(check_package_manifest(&manifest, "dist", &written).is_err());
        fs::write(
            &manifest,
            r#"{ "sideEffects": false, "a": "./dist/index.js", "b": "./dist/init.node.js" }"#,
        )
        .expect("write");
        assert!(check_package_manifest(&manifest, "dist", &written).is_err());
        fs::remove_dir_all(&dir).expect("cleanup");
    }
}
