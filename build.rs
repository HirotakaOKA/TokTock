use std::{env, fs, path::PathBuf};

// Write a Win32 .res directly so the MSVC build needs no resource compiler.
fn resource(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&32u32.to_le_bytes());
    for value in [0xffff, kind, 0xffff, id] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0x1030u16.to_le_bytes());
    out.extend_from_slice(&0x0409u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(data);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

fn main() {
    println!("cargo:rerun-if-changed=packaging/windows/toktock.ico");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
    {
        return;
    }
    let ico = fs::read("packaging/windows/toktock.ico").expect("read application icon");
    let count = u16::from_le_bytes(ico[4..6].try_into().unwrap());
    let mut res = Vec::new();
    resource(&mut res, 0, 0, &[]);
    // The first record is the required null resource header.
    res[16..24].fill(0);
    let mut group = ico[..6].to_vec();
    for i in 0..count {
        let entry = &ico[6 + i as usize * 16..][..16];
        let size = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        resource(&mut res, 3, i + 1, &ico[offset..offset + size]);
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&(i + 1).to_le_bytes());
    }
    resource(&mut res, 14, 1, &group);
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("toktock.res");
    fs::write(&path, res).expect("write application resources");
    println!("cargo:rustc-link-arg-bin=toktock={}", path.display());
}
