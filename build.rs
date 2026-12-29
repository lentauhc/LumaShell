#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
use std::{env, fs, path::PathBuf};

// An application icon assembled at build time without an extra runtime asset.
#[cfg(windows)]
fn application_icon() -> Vec<u8> {
    let sizes = [16usize, 32, 48, 64, 128, 256];
    let mut output = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut images = Vec::new();
    for n in sizes {
        let count = n * n * 4;
        let mask = n.div_ceil(32) * 4 * n;
        let len = 40 + count + mask;
        let offset = 6 + 16 * sizes.len() + images.len();
        output.extend_from_slice(&[n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        output.extend_from_slice(&(len as u32).to_le_bytes());
        output.extend_from_slice(&(offset as u32).to_le_bytes());
        for field in [
            40,
            n as u32,
            n as u32 * 2,
            0x00200001,
            0,
            count as u32,
            0,
            0,
            0,
            0,
        ] {
            images.extend_from_slice(&field.to_le_bytes());
        }
        for y in (0..n).rev() {
            for x in 0..n {
                let u = (x as f32 + 0.5) / n as f32;
                let v = (y as f32 + 0.5) / n as f32;
                let d = ((u - 0.5).abs() - 0.24)
                    .max(0.)
                    .hypot(((v - 0.5).abs() - 0.24).max(0.));
                let opacity = (((0.229 - d) * n as f32 + 0.5).clamp(0., 1.) * 255.) as u8;
                let curve = 0.83 - 0.66 * u + 0.104 * (u * 5.65).sin();
                let line = v - curve;
                let soft = (1. - line.abs() * 3.2).max(0.);
                let other = (1. - (line + 0.22).abs() * 3.8).max(0.);
                let rgb = if line < 0. {
                    [
                        156. + 91. * soft + 44. * other,
                        87. + 147. * soft + 65. * other,
                        57. + 157. * soft + 64. * other,
                    ]
                } else {
                    [
                        41. + 155. * soft + 35. * v,
                        49. + 131. * soft + 35. * v,
                        98. + 122. * soft + 31. * v,
                    ]
                };
                images.extend_from_slice(&[rgb[2] as u8, rgb[1] as u8, rgb[0] as u8, opacity]);
            }
        }
        images.resize(images.len() + mask, 0);
    }
    output.extend_from_slice(&images);
    output
}
#[cfg(windows)]
fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=build.rs");
    let icon = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("luma.ico");
    fs::write(&icon, application_icon()).unwrap();
    winresource::WindowsResource::new()
        .set_icon(icon.to_str().unwrap())
        .set("ProductName","Luma Shell")
        .set("FileDescription","Luma Shell")
        .set("OriginalFilename","LumaShell.exe")
        .set_manifest(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity name="Luma.Shell" version="2.4.4.0" processorArchitecture="*" type="win32"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
  </windowsSettings></application>
</assembly>"#).compile().unwrap();
}
