//! The build's name for bug reports and the F3 overlay (ADR 0023): the commit, and "+changes" when files it
//! tracks differ from it.
fn main() {
    let git = |args: &[&str]| {
        let o = std::process::Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let commit = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".into());
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    println!("cargo:rustc-env=TECHNOAPE_BUILD={commit}{}", if dirty { "+changes" } else { "" });
    // again on a commit, a checkout or a change to the sources
    if let Some(dir) = git(&["rev-parse", "--absolute-git-dir"]) {
        for f in ["HEAD", "index"] {
            println!("cargo:rerun-if-changed={dir}/{f}");
        }
    }
    for d in ["../engine/src", "../server/src", "src", "../../data"] {
        println!("cargo:rerun-if-changed={d}");
    }
    version_info();
}

/// Windows exe icon (tools/icon.py), name, product and version (Properties > Details): compiled by the SDK's rc.exe if
/// present, by MinGW's windres in a cloud session's build.
fn version_info() {
    let msvc = match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => true,
        Ok("gnu") if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") => false,
        _ => return,
    };
    let kit = || {
        let d = std::fs::read_dir(r"C:\Program Files (x86)\Windows Kits\10\bin").ok()?;
        let mut kits: Vec<_> = d.flatten().map(|e| e.path().join(r"x64\rc.exe")).filter(|p| p.is_file()).collect();
        kits.sort();
        kits.pop()
    };
    let Some(rc) = (if msvc { kit() } else { Some("x86_64-w64-mingw32-windres".into()) }) else {
        println!("cargo:warning=no rc.exe from the Windows SDK: the exe has no icon and no version information");
        return;
    };
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    // (beside the script and named alone: a folder's name in a .rc is read by the PC's code page)
    std::fs::copy("../../data/icon/icon.ico", out.join("icon.ico")).expect("data/icon/icon.ico");
    let v: Vec<u32> = env!("CARGO_PKG_VERSION").split('.').map(|n| n.parse().unwrap_or(0)).collect();
    let (a, b, c) = (v[0], v[1], v[2]);
    let s = |k: &str, val: &str| format!("      VALUE \"{k}\", \"{val}\"\n");
    let rc_text = format!(
        "1 ICON \"icon.ico\"\n1 VERSIONINFO\nFILEVERSION {a},{b},{c},0\nPRODUCTVERSION {a},{b},{c},0\nFILEOS 0x40004\nFILETYPE 0x1\n\
         BEGIN\n  BLOCK \"StringFileInfo\"\n  BEGIN\n    BLOCK \"040904B0\"\n    BEGIN\n{}{}{}{}{}{}{}    END\n  END\n\
         BLOCK \"VarFileInfo\"\n  BEGIN\n    VALUE \"Translation\", 0x409, 1200\n  END\nEND\n",
        s("CompanyName", "TechnoApe"),
        s("FileDescription", "TechnoApe"),
        s("ProductName", "TechnoApe"),
        s("InternalName", "technoape"),
        s("OriginalFilename", "TechnoApe.exe"),
        s("FileVersion", &format!("{a}.{b}.{c}")),
        s("ProductVersion", &format!("{a}.{b}.{c}")),
    );
    std::fs::write(out.join("version.rc"), rc_text).unwrap();
    // (windres makes an object file, which is what MinGW's linker takes)
    let res = out.join(if msvc { "version.res" } else { "version.o" });
    let mut cmd = std::process::Command::new(rc);
    if msvc { cmd.args(["/nologo", "/fo"]).arg(&res) } else { cmd.args(["-O", "coff", "-o"]).arg(&res) };
    let ok = cmd.arg("version.rc").current_dir(&out).status();
    if ok.is_ok_and(|s| s.success()) {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    } else {
        println!("cargo:warning=the resource compiler failed: the exe has no icon and no version information");
    }
}
