//! Link the interpreter stack and the WASI session entry point.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref() == Ok("wasm") {
        // `correxxt::INTERPRETER_STACK_BYTES` on this target, and what runs outside it. First in
        // memory, so that an overrun traps instead of writing over the statics.
        println!("cargo:rustc-link-arg=-zstack-size={}", 1280 * 1024);
        println!("cargo:rustc-link-arg=--stack-first");
    }
    if std::env::var("TARGET").as_deref() == Ok("wasm32-wasip1") {
        // The JavaScript host calls _initialize once per session. Rust 1.100
        // links the WASI reactor startup object for cdylibs. On earlier Rust,
        // let wasm-ld pull it in only if the symbol is still undefined.
        for arg in [
            "--export=_initialize",
            "--start-lib",
            "-l:crt1-reactor.o",
            "--end-lib",
        ] {
            println!("cargo:rustc-link-arg-cdylib={arg}");
        }
    }
}
