// sherpa-onnx-sys copies its shared libraries next to our binary, but its own rpath argument does not
// reach our link (cargo applies a dependency's link args to that dependency only). Look next to the
// binary, like the crate intends.
fn main() {
    println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
}
