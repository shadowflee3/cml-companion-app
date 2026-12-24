//! Runs before the app is built.
//!
//! Always: makes telemetry.desc, the compiled form of CIG's telemetry schema that src/privacy.rs uses. It comes from
//! the .proto files of the exact SDK version pinned in Cargo.lock, so this repository holds no file of CIG's SDK.
//!
//! For Windows: puts the icon, the version information and a manifest (modern controls, sharp text on large screens, no
//! admin rights) into the .exe, with windres from MinGW-w64.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

include!("src/icon_draw.rs");

const ICON_SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 128];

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

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed=src/icon_draw.rs");
    println!("cargo:rerun-if-env-changed=PROTOC");
    println!("cargo:rerun-if-env-changed=WINDRES");
    let out = PathBuf::from(var("OUT_DIR"));
    compile_schema(&out.join("telemetry.desc"));
    if var("CARGO_CFG_TARGET_OS") == "windows" {
        add_windows_resources(&out);
    }
}

/// A variable that Cargo always sets for a build script.
fn var(name: &str) -> String {
    env::var(name).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn compile_schema(to: &Path) {
    let protoc = env::var("PROTOC").unwrap_or_else(|_| "protoc".to_owned());
    let compiled = Command::new(protoc)
        .current_dir(sdk_folder().join("proto"))
        .arg("--include_imports")
        .arg(format!("--descriptor_set_out={}", to.display()))
        .args(["sc/game/telemetry/v1/api.proto", "sc/game/telemetry/v1/types.proto"])
        .status();
    assert!(
        compiled.is_ok_and(|status| status.success()),
        "protoc could not compile the telemetry schema. Install protoc, or set PROTOC to its path."
    );
}

/// Where Cargo put the part of CIG's SDK that holds the .proto files.
fn sdk_folder() -> PathBuf {
    let manifest = Path::new(&var("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let output = Command::new(var("CARGO"))
        .args(["metadata", "--format-version=1", "--locked", "--offline", "--filter-platform", &var("TARGET")])
        .arg("--manifest-path")
        .arg(manifest)
        .output()
        .expect("cargo runs this script, so it can be started");
    assert!(output.status.success(), "cargo metadata failed: {}", String::from_utf8_lossy(&output.stderr));
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).expect("cargo metadata gives JSON");
    let packages = metadata["packages"].as_array().expect("cargo metadata lists the packages");
    let sdk = packages.iter().find(|p| p["name"] == "sc-telemetry-proto").expect("Cargo.toml names this package");
    let sdk = Path::new(sdk["manifest_path"].as_str().expect("every package has a path"));
    sdk.parent().expect("the path ends with a file name").to_owned()
}

fn add_windows_resources(out: &Path) {
    if var("CARGO_CFG_TARGET_ENV") != "gnu" {
        println!("cargo:warning=Without MinGW-w64, the .exe has no icon, version information and manifest.");
        return;
    }
    let write = |name: &str, content: &[u8]| fs::write(out.join(name), content).expect("OUT_DIR can be written to");
    write("app.ico", &icon_file());
    write("app.manifest", MANIFEST.as_bytes());
    write("app.rc", resource_script(&var("CARGO_PKG_VERSION")).as_bytes());

    let windres = env::var("WINDRES").unwrap_or_else(|_| "x86_64-w64-mingw32-windres".to_owned());
    let object = out.join("app_res.o");
    let made = Command::new(&windres).current_dir(out).args(["app.rc", "-O", "coff", "-o"]).arg(&object).status();
    assert!(
        made.is_ok_and(|status| status.success()),
        "{windres} failed. Install MinGW-w64, or set WINDRES to its path."
    );
    println!("cargo:rustc-link-arg-bins={}", object.display());
}

/// What windres needs to know. The first number of a line is the resource's own, and 24 means "manifest".
fn resource_script(version: &str) -> String {
    let numbers = version.replace('.', ",") + ",0";
    format!(
        r#"1 ICON "app.ico"
1 24 "app.manifest"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "CML.tools"
      VALUE "FileDescription", "CML Companion"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "cml-companion"
      VALUE "OriginalFilename", "cml-companion.exe"
      VALUE "ProductName", "CML Companion"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    )
}

/// The icon in every size, as an .ico file: a header, a list of the images, and then the images.
fn icon_file() -> Vec<u8> {
    const HEADER: usize = 6;
    const LIST_ENTRY: usize = 16;
    let images = ICON_SIZES.map(icon_image);
    let mut file = Vec::new();
    // Reserved, type 1 (icon), number of images.
    for value in [0, 1, ICON_SIZES.len() as u16] {
        file.extend(value.to_le_bytes());
    }
    let mut offset = HEADER + LIST_ENTRY * images.len();
    for (size, image) in ICON_SIZES.iter().zip(&images) {
        // Width, height, no palette, reserved.
        file.extend([*size as u8, *size as u8, 0, 0]);
        // Colour planes, bits per pixel.
        file.extend([1u16, 32].iter().flat_map(|value| value.to_le_bytes()));
        file.extend([image.len() as u32, offset as u32].iter().flat_map(|value| value.to_le_bytes()));
        offset += image.len();
    }
    file.extend(images.concat());
    file
}

/// One image of an .ico file: a BITMAPINFOHEADER, the pixels, and a mask.
fn icon_image(size: u32) -> Vec<u8> {
    let mut image = Vec::new();
    // Header size, width, and height. The height counts the pixels and the mask.
    image.extend([40, size, size * 2].iter().flat_map(|value| value.to_le_bytes()));
    // Colour planes, bits per pixel.
    image.extend([1u16, 32].iter().flat_map(|value| value.to_le_bytes()));
    // Compression, image size, resolution (2) and palette (2): not used.
    image.extend([0; 6 * 4]);
    // The bottom row comes first, and blue comes before red.
    let pixels = draw_icon(size, ACCENT_ON);
    for row in pixels.chunks_exact(size as usize * 4).rev() {
        image.extend(row.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]));
    }
    // An empty mask: the alpha values decide what is see-through. Its rows are padded to 32 bits.
    let mask = size.div_ceil(32) * 4 * size;
    image.resize(image.len() + mask as usize, 0);
    image
}
