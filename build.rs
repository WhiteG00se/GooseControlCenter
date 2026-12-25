use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-env-changed=WINDRES");

    let windres = env::var("WINDRES")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "windres".to_string());

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let res_obj = out_dir.join("app_icon.o");

    let status = Command::new(&windres)
        .args([
            "-O",
            "coff",
            "-i",
            "assets/app.rc",
            "-o",
            res_obj.to_str().expect("non-UTF8 OUT_DIR"),
        ])
        .status()
        .unwrap_or_else(|e| panic!("failed to run windres ({windres}): {e}"));

    assert!(status.success(), "windres failed with status {status}");
    println!("cargo:rustc-link-arg={}", res_obj.display());
}
