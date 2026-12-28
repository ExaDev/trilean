//! Records where the interpreter's libpython is in the binaries that link it, the test binary among them. A standalone Python, as mise and uv install it, names its library relative to an rpath, so without this the tests abort on macOS before they run. An extension module, as the wheel is, links no libpython and gets nothing.

fn main() {
    pyo3_build_config::add_libpython_rpath_link_args();
}
