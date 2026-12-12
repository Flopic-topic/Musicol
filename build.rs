//! Иконка exe: PNG/ICO вшиваются в ресурс Windows при сборке.
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/musicol.rc");
    println!("cargo:rerun-if-changed=assets/logo.ico");

    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") {
        return;
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let object = out_dir.join("musicol_icon.o");
    let mut candidates: Vec<String> = Vec::new();
    if let Ok(path) = std::env::var("WINDRES") {
        candidates.push(path);
    }
    candidates.push("windres".to_string());
    candidates.push("x86_64-w64-mingw32-windres".to_string());

    for windres in &candidates {
        let result = Command::new(windres)
            .arg("--input-format=rc")
            .arg("--output-format=coff")
            .arg("-i")
            .arg("assets/musicol.rc")
            .arg("-o")
            .arg(&object)
            .output();
        match result {
            Ok(output) if output.status.success() => {
                println!("cargo:rustc-link-arg={}", object.display());
                return;
            }
            Ok(output) => {
                println!(
                    "cargo:warning=windres ({windres}) не собрал иконку: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                );
            }
            Err(_) => {}
        }
    }
    println!("cargo:warning=иконка exe пропущена: windres не найден");
}
