//! Puts the logo inside the executable, for File Explorer, shortcuts and the taskbar.
//! The linker takes a compiled resource file (`.res`), simple enough to write here.

use std::path::Path;
use std::{env, fs};

const ICON: &str = "../../docs/brand/fansentry.ico";
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let ico = fs::read(ICON).expect("the icon could not be read");
    let out = env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let file = Path::new(&out).join("icon.res");
    fs::write(&file, resources(&ico)).expect("the resource file could not be written");
    println!("cargo:rustc-link-arg-bins={}", file.display());
}

fn resources(ico: &[u8]) -> Vec<u8> {
    // Every resource file starts with an empty resource.
    let mut res = Vec::new();
    add(&mut res, 0, 0, &[]);
    // The group has the same header and list as the `.ico`, but each image is given by its number
    // (2 bytes) instead of its position in the file (4 bytes).
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut group = ico[..6].to_vec();
    for (number, entry) in (1..=count).zip(ico[6..].as_chunks::<16>().0) {
        let field = |at: usize| {
            let bytes = entry[at..at + 4].try_into().expect("four bytes");
            u32::from_le_bytes(bytes) as usize
        };
        let (size, start) = (field(8), field(12));
        add(&mut res, RT_ICON, number, &ico[start..start + size]);
        group.extend(&entry[..12]);
        group.extend(number.to_le_bytes());
    }
    add(&mut res, RT_GROUP_ICON, 1, &group);
    res
}

fn add(res: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    const HEADER: u32 = 32;
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(HEADER.to_le_bytes());
    // 0xFFFF says that a number follows, not a text.
    for id in [0xFFFF, kind, 0xFFFF, name] {
        res.extend(id.to_le_bytes());
    }
    // Version, flags, language and characteristics: none.
    res.extend([0; 16]);
    res.extend(data);
    res.resize(res.len().next_multiple_of(4), 0);
}
