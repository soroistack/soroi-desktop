//! Links the Chromium library (CEF) with the changes of Rove. It is not a cargo dependency, because it is 380 MB: an
//! installed Rove has it in `/usr/lib/rove`, and `CEF_PATH` names any other folder of `scripts/fetch-cef.sh`.

use std::path::Path;

fn main() {
    println!("cargo::rerun-if-env-changed=CEF_PATH");
    println!("cargo::rustc-check-cfg=cfg(no_cef)");
    let dir = std::env::var("CEF_PATH").unwrap_or_else(|_| "/usr/lib/rove".into());
    let file = Path::new(&dir).join("libcef.so");
    println!("cargo::rerun-if-changed={}", file.display());
    if !file.exists() {
        // Tests and lints need no browser, so the workspace still builds without it.
        println!(
            "cargo::warning=no Chromium library in {dir}: this rove cannot open a window. See apps/rove/README.md"
        );
        println!("cargo::rustc-link-arg=-Wl,--unresolved-symbols=ignore-all");
        println!("cargo::rustc-cfg=no_cef");
    } else {
        println!("cargo::rustc-link-search=native={dir}");
        println!("cargo::rustc-link-lib=dylib=cef");
        println!("cargo::rustc-link-arg=-Wl,-rpath,$ORIGIN/../lib/rove:{dir}");
    }
}
