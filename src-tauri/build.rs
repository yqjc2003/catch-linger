use std::{env, fs, io::Write, path::PathBuf};

fn main() {
    // Bundle only runtime files, never signing keys or previously generated archives.
    let files = [
        "manifest.json",
        "background.js",
        "capture-page.js",
        "prepare-page.js",
        "icon16.png",
        "icon48.png",
        "icon128.png",
    ];
    let (mut archive, mut central) = (Vec::new(), Vec::new());
    for name in files {
        let path = PathBuf::from("../extension").join(name);
        println!("cargo:rerun-if-changed={}", path.display());
        let data = fs::read(path).expect("read extension file");
        let mut crc = !0u32;
        for byte in &data {
            crc ^= *byte as u32;
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
            }
        }
        crc = !crc;
        let size = u32::try_from(data.len()).expect("extension file too large");
        let offset = u32::try_from(archive.len()).expect("extension archive too large");
        let n = name.len() as u16;
        archive.write_all(&0x04034b50u32.to_le_bytes()).unwrap();
        for v in [20u16, 0, 0, 0, 0] {
            archive.write_all(&v.to_le_bytes()).unwrap();
        }
        for v in [crc, size, size] {
            archive.write_all(&v.to_le_bytes()).unwrap();
        }
        for v in [n, 0] {
            archive.write_all(&v.to_le_bytes()).unwrap();
        }
        archive.extend_from_slice(name.as_bytes());
        archive.extend_from_slice(&data);
        central.write_all(&0x02014b50u32.to_le_bytes()).unwrap();
        for v in [20u16, 20, 0, 0, 0, 0] {
            central.write_all(&v.to_le_bytes()).unwrap();
        }
        for v in [crc, size, size] {
            central.write_all(&v.to_le_bytes()).unwrap();
        }
        for v in [n, 0, 0, 0, 0] {
            central.write_all(&v.to_le_bytes()).unwrap();
        }
        for v in [0u32, offset] {
            central.write_all(&v.to_le_bytes()).unwrap();
        }
        central.extend_from_slice(name.as_bytes());
    }
    let (offset, size) = (archive.len() as u32, central.len() as u32);
    archive.extend_from_slice(&central);
    archive.write_all(&0x06054b50u32.to_le_bytes()).unwrap();
    for v in [0u16, 0, files.len() as u16, files.len() as u16] {
        archive.write_all(&v.to_le_bytes()).unwrap();
    }
    for v in [size, offset] {
        archive.write_all(&v.to_le_bytes()).unwrap();
    }
    archive.write_all(&0u16.to_le_bytes()).unwrap();
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("catchlinger-extension.zip"),
        archive,
    )
    .expect("write extension archive");
    tauri_build::build()
}
