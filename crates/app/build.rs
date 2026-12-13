//! Gives the Windows exe its icon and version resource (the name Task
//! Manager and the file's properties show). Nothing is done for other
//! systems.

use std::env;
use std::fs;
use std::path::PathBuf;

include!("src/icon_art.rs");

/// The sizes Windows picks from for Explorer, the taskbar and title bars.
const SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon_art.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let ico = out.join("mergen3d.ico");
    fs::write(&ico, ico_file(&SIZES)).expect("the icon can be written to OUT_DIR");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(ico.to_str().expect("OUT_DIR is UTF-8"))
        .set("ProductName", "MERGEN3D")
        .set("FileDescription", "MERGEN3D")
        .set("OriginalFilename", "mergen3d.exe")
        .set("LegalCopyright", "The MERGEN3D Developers; MIT OR Apache-2.0");
    resource.compile().expect("the Windows resource compiles (rc.exe of the Windows SDK)");
}

/// An `.ico` holding the icon at each of `sizes`, each as a PNG.
fn ico_file(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|&size| png_of(size)).collect();
    let count = u16::try_from(sizes.len()).expect("a few sizes");
    let mut file = Vec::new();
    file.extend_from_slice(&0u16.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * sizes.len();
    for (&size, image) in sizes.iter().zip(&images) {
        // 256 is written as 0.
        let side = u8::try_from(size).unwrap_or(0);
        file.extend_from_slice(&[side, side, 0, 0]);
        file.extend_from_slice(&1u16.to_le_bytes());
        file.extend_from_slice(&32u16.to_le_bytes());
        file.extend_from_slice(&u32::try_from(image.len()).expect("small").to_le_bytes());
        file.extend_from_slice(&u32::try_from(offset).expect("small").to_le_bytes());
        offset += image.len();
    }
    for image in images {
        file.extend_from_slice(&image);
    }
    file
}

/// The icon at `size` as a PNG file.
fn png_of(size: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, size, size);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("a PNG header");
    writer.write_image_data(&icon_rgba(size)).expect("the PNG's pixels");
    writer.finish().expect("the PNG's end");
    out
}
