//! Embeds `assets/icon.ico` as Windows resource ID 1 (`RT_GROUP_ICON`) without external tools or crates.

use std::env;
use std::fs;
use std::path::PathBuf;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const APP_ICON_ID: u16 = 1;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let ico = fs::read("assets/icon.ico").expect("failed to read assets/icon.ico");
    let res = build_icon_res(&ico);
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set")).join("icon.res");
    fs::write(&out, res).expect("failed to write icon.res");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

fn build_icon_res(ico: &[u8]) -> Vec<u8> {
    assert!(ico.len() >= 6, "invalid .ico header");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    assert!(count > 0 && ico.len() >= 6 + count * 16, "truncated .ico directory");

    let mut res = Vec::with_capacity(ico.len() + 512);
    // Standard 32-byte empty header required at the start of a 32-bit .res file.
    push_res_entry(&mut res, 0, 0, 0, 0, &[]);

    let mut group = Vec::with_capacity(6 + count * 14);
    group.extend_from_slice(&ico[0..6]);

    for i in 0..count {
        let entry = &ico[6 + i * 16..6 + (i + 1) * 16];
        let size = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        let image = &ico[offset..offset + size];
        let icon_id = (i + 1) as u16;

        push_res_entry(&mut res, RT_ICON, icon_id, 0x1010, 0x0409, image);
        group.extend_from_slice(&entry[0..12]);
        group.extend_from_slice(&icon_id.to_le_bytes());
    }

    push_res_entry(&mut res, RT_GROUP_ICON, APP_ICON_ID, 0x1030, 0x0409, &group);
    res
}

fn push_res_entry(out: &mut Vec<u8>, res_type: u16, res_id: u16, flags: u16, lang: u16, data: &[u8]) {
    let data_size = data.len() as u32;
    let header_size: u32 = 32;
    out.extend_from_slice(&data_size.to_le_bytes());
    out.extend_from_slice(&header_size.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_type.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    out.extend_from_slice(&flags.to_le_bytes()); // MemoryFlags
    out.extend_from_slice(&lang.to_le_bytes()); // LanguageId
    out.extend_from_slice(&0u32.to_le_bytes()); // Version
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(data);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}
