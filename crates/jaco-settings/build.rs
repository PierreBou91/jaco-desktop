// Like the `jaco` binary: find the shared libraries next to the binary.
fn main() {
    println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
}
