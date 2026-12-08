//! Links `syntax-coverage` with one writable segment, so valgrind always reads its symbols.
//!
//! With RELRO, the linker writes two writable segments. When the first ends on a page boundary,
//! valgrind 3.22 (Ubuntu 24.04's, which CI installs) merges their mappings into one, waits for a
//! second that never comes, and reads no symbols: the instruction-count guard then counts nothing in
//! its measured functions. Without RELRO there is one writable segment, whatever the layout.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-bin=syntax-coverage=-Wl,-z,norelro");
    }
}
