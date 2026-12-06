//! The description of a package: the data the generator is given.

use std::path::Path;

/// What a package's generated files are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The package is the binding's own API: its entry point re-exports the binding and registers the error classes.
    Api,
    /// The package's own modules import files generated beside them, so the generated files are not the package's entry point. The package's [`Companion`] writes the files that are particular to it.
    Companion,
}

/// A package built from a binding crate.
pub struct Package<'a> {
    /// The package's name, and its directory under `packages`.
    pub name: &'a str,
    /// The crate whose wasm module the package ships.
    pub binding: &'a str,
    /// The stem of the files `wasm-bindgen` writes (`<glue>.js`, `<glue>_bg.wasm`).
    pub glue: &'a str,
    /// The directory of the package the generated files are written to.
    pub out_dir: &'a str,
    /// What the generated files are.
    pub kind: Kind,
    /// The module of error classes the binding imports as `./errors.js`, as JavaScript.
    pub errors_js: &'a str,
    /// The declarations of those classes.
    pub errors_declarations: &'a str,
    /// The `--cfg` flag a build with the limits on what the module reads lifted is compiled with, for a package that has such a build.
    pub measure_cfg: Option<&'a str>,
}

/// The files of a [`Kind::Companion`] package that are particular to it, written after the generator's own.
pub trait Companion {
    /// Writes the package's own generated files into `dist`, whose parent is the package's directory.
    ///
    /// # Errors
    /// A message naming the file that could not be written, or the input that could not be read.
    fn write(&self, package: &Package<'_>, dist: &Path) -> Result<(), String>;
}
