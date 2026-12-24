//! For Windows builds: puts the app icon, version info and a manifest (modern controls, DPI aware)
//! into the .exe. Uses windres from mingw (x86_64-w64-mingw32-windres or windres, or $WINDRES).
//! If no windres is found the build still works, just without the .exe icon.
//!
//! For every build: makes telemetry.desc (the compiled form of CIG's telemetry schema, used by src/full.rs) from the
//! .proto files of the exact SDK version pinned in Cargo.lock, so no file from CIG's SDK has to be in this repository.

use std::path::Path;
use std::process::Command;

include!("src/icon_draw.rs");

fn ico(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&s| {
            let rgba = draw_icon(s, ACCENT_ON);
            let mut b = Vec::new();
            // BITMAPINFOHEADER; height is doubled (colour rows + mask rows).
            for v in [40u32, s, s * 2] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            b.extend_from_slice(&1u16.to_le_bytes());
            b.extend_from_slice(&32u16.to_le_bytes());
            for _ in 0..6 {
                b.extend_from_slice(&0u32.to_le_bytes());
            }
            // BGRA, bottom row first.
            for y in (0..s).rev() {
                for x in 0..s {
                    let i = ((y * s + x) * 4) as usize;
                    b.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
                }
            }
            // AND mask (all zero: alpha decides), rows padded to 32 bits.
            let row = s.div_ceil(32) * 4;
            b.extend(std::iter::repeat_n(0u8, (row * s) as usize));
            b
        })
        .collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, img) in sizes.iter().zip(&images) {
        let d = if *s >= 256 { 0 } else { *s as u8 };
        out.extend_from_slice(&[d, d, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        out.extend_from_slice(&img);
    }
    out
}

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="CML.Companion" version="1.0.0.0"/>
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
      processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
  </application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true</dpiAware>
  </windowsSettings></application>
</assembly>
"#;

/// Finds the pinned SDK's .proto folder through `cargo metadata` and compiles the schema with protoc
/// (the SDK itself needs protoc to build, too).
fn telemetry_schema(out: &Path) {
    let cargo = std::env::var("CARGO").expect("CARGO");
    let dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let target = std::env::var("TARGET").expect("TARGET");
    let o = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--locked", "--offline", "--filter-platform", &target, "--manifest-path"])
        .arg(Path::new(&dir).join("Cargo.toml"))
        .output()
        .expect("cargo metadata");
    assert!(o.status.success(), "cargo metadata failed: {}", String::from_utf8_lossy(&o.stderr));
    let meta: serde_json::Value = serde_json::from_slice(&o.stdout).expect("cargo metadata output");
    let sdk = meta["packages"]
        .as_array()
        .and_then(|a| a.iter().find(|p| p["name"] == "sc-telemetry-proto"))
        .and_then(|p| p["manifest_path"].as_str())
        .expect("sc-telemetry-proto is a dependency");
    let proto = Path::new(sdk).parent().expect("folder").join("proto");
    let protoc = std::env::var("PROTOC").unwrap_or_else(|_| "protoc".to_owned());
    let ok = Command::new(&protoc)
        .current_dir(&proto)
        .arg("--include_imports")
        .arg(format!("--descriptor_set_out={}", out.join("telemetry.desc").display()))
        .args(["sc/game/telemetry/v1/api.proto", "sc/game/telemetry/v1/types.proto"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok, "protoc could not compile the telemetry schema. Install protoc or set PROTOC to its path.");
}

fn main() {
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-env-changed=PROTOC");
    telemetry_schema(Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")));
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon_draw.rs");
    println!("cargo:rerun-if-env-changed=WINDRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:warning=MSVC build: no .exe icon/manifest added (needs windres).");
        return;
    }
    let out = std::env::var("OUT_DIR").expect("OUT_DIR");
    let out = Path::new(&out);
    std::fs::write(out.join("app.ico"), ico(&[16, 20, 24, 32, 40, 48, 64, 128])).expect("write ico");
    std::fs::write(out.join("app.manifest"), MANIFEST).expect("write manifest");

    let ver = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut nums: Vec<u32> = ver.split(['.', '-']).filter_map(|p| p.parse().ok()).collect();
    nums.resize(4, 0);
    let commas = format!("{},{},{},{}", nums[0], nums[1], nums[2], nums[3]);
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "app.ico"
1 24 "app.manifest"
1 VERSIONINFO
FILEVERSION {commas}
PRODUCTVERSION {commas}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "CML.tools"
      VALUE "FileDescription", "CML Companion"
      VALUE "FileVersion", "{ver}"
      VALUE "InternalName", "cml-companion"
      VALUE "OriginalFilename", "cml-companion.exe"
      VALUE "ProductName", "CML Companion"
      VALUE "ProductVersion", "{ver}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    std::fs::write(out.join("app.rc"), rc).expect("write rc");

    let mut tools = Vec::new();
    if let Ok(w) = std::env::var("WINDRES") {
        tools.push(w);
    }
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    tools.push(format!("{arch}-w64-mingw32-windres"));
    tools.push("windres".to_owned());
    let res = out.join("app_res.o");
    for t in &tools {
        let ok = Command::new(t)
            .current_dir(out)
            .args(["-i", "app.rc", "-O", "coff", "-o"])
            .arg(&res)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            println!("cargo:rustc-link-arg-bins={}", res.display());
            return;
        }
    }
    println!("cargo:warning=windres not found: the .exe is built without its icon and manifest.");
}
