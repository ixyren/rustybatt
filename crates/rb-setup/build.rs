use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets_dir = manifest_dir.join("../../assets");
    let rc_path = assets_dir.join("app.rc");
    let ico_path = assets_dir.join("rustybatt.ico");

    println!("cargo:rerun-if-changed={}", rc_path.display());
    println!("cargo:rerun-if-changed={}", ico_path.display());

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "msvc" {
        let res_path = out_dir.join("rustybatt_res.res");
        let rc_bin = find_msvc_rc().unwrap_or_else(|| PathBuf::from("rc.exe"));
        let status = Command::new(&rc_bin)
            .current_dir(&assets_dir)
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg("app.rc")
            .status()
            .unwrap_or_else(|e| panic!("failed to execute {}: {e}", rc_bin.display()));
        if !status.success() {
            panic!("rc.exe failed with status {status}");
        }
        println!("cargo:rustc-link-arg={}", res_path.display());
    } else {
        let obj_path = out_dir.join("rustybatt_res.o");
        let windres = if Command::new("llvm-windres").arg("--version").output().is_ok() {
            "llvm-windres"
        } else {
            "windres"
        };
        let status = Command::new(windres)
            .current_dir(&assets_dir)
            .args(["-i", "app.rc", "-O", "coff", "-o"])
            .arg(&obj_path)
            .status()
            .unwrap_or_else(|e| panic!("failed to execute {windres}: {e}"));
        if !status.success() {
            panic!("{windres} failed with status {status}");
        }
        println!("cargo:rustc-link-arg={}", obj_path.display());
    }
}

fn find_msvc_rc() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut best: Option<PathBuf> = None;
    if let Ok(entries) = std::fs::read_dir(kits) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        for dir in versions.into_iter().rev() {
            let candidate = dir.join("x64").join("rc.exe");
            if candidate.exists() {
                best = Some(candidate);
                break;
            }
        }
    }
    best
}
