// Embeds bitflow.manifest and assets/bitflow.ico with the MSVC linker; no resource crate needed.
use std::path::Path;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    println!("cargo:rerun-if-changed=bitflow.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
        root.join("bitflow.manifest").display()
    );

    println!("cargo:rerun-if-changed=assets/bitflow.ico");
    let ico =
        std::fs::read(root.join("assets/bitflow.ico")).expect("assets/bitflow.ico is readable");
    let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let res = Path::new(&out).join("icon.res");
    std::fs::write(&res, icon_res(&ico)).expect("OUT_DIR is writable");
    println!("cargo:rustc-link-arg-bins={}", res.display());
}

/// Turns an .ico file into a .res file: one `RT_ICON` per image plus the group that names them.
fn icon_res(ico: &[u8]) -> Vec<u8> {
    let u16_at = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]);
    let u32_at = |i: usize| u32::from(u16_at(i)) | u32::from(u16_at(i + 2)) << 16;
    assert!(u16_at(0) == 0 && u16_at(2) == 1, "not an .ico file");
    let count = u16_at(4);

    let mut res = Vec::new();
    push(&mut res, 0, 0, &[]); // the empty entry that opens every .res file
    let mut group = ico[..6].to_vec();
    for id in 1..=count {
        // 16-byte directory entry: the last 4 bytes (file offset) become a 2-byte resource id.
        let entry = 6 + 16 * usize::from(id - 1);
        let len = u32_at(entry + 8) as usize;
        let start = u32_at(entry + 12) as usize;
        push(&mut res, RT_ICON, id, &ico[start..start + len]);
        group.extend_from_slice(&ico[entry..entry + 12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    push(&mut res, RT_GROUP_ICON, 1, &group);
    res
}

/// Appends one resource: 32-byte header with numeric type and name, then 4-byte aligned data.
fn push(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    let len = u32::try_from(data.len()).expect("icon image under 4 GiB");
    let language: u16 = if kind == 0 { 0 } else { 0x0409 };
    res.extend_from_slice(&len.to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    for word in [0xFFFF, kind, 0xFFFF, id, 0, 0, 0, language, 0, 0, 0, 0] {
        res.extend_from_slice(&word.to_le_bytes());
    }
    res.extend_from_slice(data);
    res.resize(res.len().next_multiple_of(4), 0);
}
