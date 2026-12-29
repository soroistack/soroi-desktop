//! Links the Chromium library (CEF) of Rove to `twofold-web`. An installed Rove has it in `/usr/lib/rove`, and
//! `CEF_PATH` names any other folder of `apps/rove/scripts/fetch-cef.sh`.

use std::path::Path;

fn main() {
    println!("cargo::rerun-if-env-changed=CEF_PATH");
    println!("cargo::rustc-check-cfg=cfg(no_cef)");
    let dir = std::env::var("CEF_PATH").unwrap_or_else(|_| "/usr/lib/rove".into());
    let file = Path::new(&dir).join("libcef.so");
    println!("cargo::rerun-if-changed={}", file.display());
    if file.exists() {
        println!("cargo::rustc-link-search=native={dir}");
        println!("cargo::rustc-link-arg-bin=twofold-web=-Wl,-rpath,/usr/lib/rove:{dir}");
    } else {
        // Tests and lints need no browser, so the workspace still builds without it.
        println!("cargo::warning=no Chromium library in {dir}: this twofold cannot show web pages");
        println!("cargo::rustc-link-arg-bin=twofold-web=-Wl,--unresolved-symbols=ignore-all");
        println!("cargo::rustc-cfg=no_cef");
    }
}
