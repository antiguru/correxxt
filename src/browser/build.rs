//! Links the module with the stack that the interpreter expects.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref() == Ok("wasm") {
        // `correxxt::INTERPRETER_STACK_BYTES` on this target, and what runs outside it. First in
        // memory, so that an overrun traps instead of writing over the statics.
        println!("cargo:rustc-link-arg-bins=-zstack-size={}", 1280 * 1024);
        println!("cargo:rustc-link-arg-bins=--stack-first");
    }
}
