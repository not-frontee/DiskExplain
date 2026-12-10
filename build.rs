//! Puts the version info, the icon and the manifest into the Windows exe.
//!
//! No resource compiler is needed: the resources are written straight into a COFF object
//! (one `.rsrc` section) that both the MSVC and the GNU linkers take as is.

use std::env;
use std::fs;
use std::path::PathBuf;

const ICON: &str = "assets/icon.ico";
const LANG: u32 = 0x0409; // English (United States)

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let (machine, reloc) = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => (0x8664u16, 3u16),  // IMAGE_REL_AMD64_ADDR32NB
        Ok("aarch64") => (0xAA64, 2),       // IMAGE_REL_ARM64_ADDR32NB
        Ok("x86") => (0x014C, 7),           // IMAGE_REL_I386_DIR32NB
        _ => return,
    };
    let version = env::var("CARGO_PKG_VERSION").unwrap();

    // (type, id, data)
    let mut res: Vec<(u32, u32, Vec<u8>)> = vec![];
    let ico = fs::read(ICON).expect("assets/icon.ico");
    let (icons, group) = icon_resources(&ico);
    for (i, data) in icons.into_iter().enumerate() {
        res.push((3, i as u32 + 1, data)); // RT_ICON
    }
    res.push((14, 1, group)); // RT_GROUP_ICON
    res.push((16, 1, version_info(&version))); // RT_VERSION
    res.push((24, 1, MANIFEST.as_bytes().to_vec())); // RT_MANIFEST

    let obj = coff(&res, machine, reloc);
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("diskexplain_resources.o");
    fs::write(&out, obj).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="not-frontee.DiskExplain" version="1.0.0.0"/>
  <description>DiskExplain - Disk Analyzer</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>
"#;

/// The images of an .ico file (each one an RT_ICON) and the RT_GROUP_ICON that lists them.
fn icon_resources(ico: &[u8]) -> (Vec<Vec<u8>>, Vec<u8>) {
    let u16_at = |o: usize| u16::from_le_bytes([ico[o], ico[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes([ico[o], ico[o + 1], ico[o + 2], ico[o + 3]]);
    assert!(u16_at(0) == 0 && u16_at(2) == 1, "not an .ico file");
    let n = u16_at(4) as usize;
    let mut images = vec![];
    let mut group = vec![];
    group.extend_from_slice(&[0, 0, 1, 0]);
    group.extend_from_slice(&(n as u16).to_le_bytes());
    for i in 0..n {
        let e = 6 + 16 * i;
        let size = u32_at(e + 8) as usize;
        let offset = u32_at(e + 12) as usize;
        images.push(ico[offset..offset + size].to_vec());
        group.extend_from_slice(&ico[e..e + 8]); // width, height, colors, reserved, planes, bit count
        group.extend_from_slice(&(size as u32).to_le_bytes());
        group.extend_from_slice(&(i as u16 + 1).to_le_bytes());
    }
    (images, group)
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect()
}

fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

/// One node of the VS_VERSIONINFO tree: wLength, wValueLength, wType, key, value, children.
fn node(key: &str, value: &[u8], value_len: u16, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut v = vec![0, 0];
    v.extend_from_slice(&value_len.to_le_bytes());
    v.extend_from_slice(&(text as u16).to_le_bytes());
    v.extend(utf16z(key));
    pad4(&mut v);
    v.extend_from_slice(value);
    for c in children {
        pad4(&mut v);
        v.extend_from_slice(c);
    }
    let len = v.len() as u16;
    v[0..2].copy_from_slice(&len.to_le_bytes());
    v
}

fn version_info(version: &str) -> Vec<u8> {
    let mut n = version.split(['.', '-', '+']).map(|p| p.parse::<u16>().unwrap_or(0));
    let (a, b, c) = (n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0));
    let ms = (a as u32) << 16 | b as u32;
    let ls = (c as u32) << 16;
    let mut fixed = vec![];
    for x in [0xFEEF04BDu32, 0x0001_0000, ms, ls, ms, ls, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend_from_slice(&x.to_le_bytes());
    }
    let full = format!("{a}.{b}.{c}.0");
    let strings = [
        ("CompanyName", "not-frontee"),
        ("FileDescription", "DiskExplain - Disk Analyzer"),
        ("FileVersion", full.as_str()),
        ("InternalName", "diskexplain"),
        ("LegalCopyright", "© frontee, MIT"),
        ("OriginalFilename", "diskexplain.exe"),
        ("ProductName", "DiskExplain"),
        ("ProductVersion", version),
        ("Comments", "https://github.com/not-frontee/DiskExplain"),
    ];
    let items: Vec<Vec<u8>> = strings
        .iter()
        .map(|(k, v)| node(k, &utf16z(v), v.encode_utf16().count() as u16 + 1, true, &[]))
        .collect();
    let table = node(&format!("{LANG:04X}04B0"), &[], 0, true, &items);
    let sfi = node("StringFileInfo", &[], 0, true, &[table]);
    let mut translation = vec![];
    translation.extend_from_slice(&(LANG as u16).to_le_bytes());
    translation.extend_from_slice(&1200u16.to_le_bytes());
    let var = node("Translation", &translation, 4, false, &[]);
    let vfi = node("VarFileInfo", &[], 0, true, &[var]);
    node("VS_VERSION_INFO", &fixed, fixed.len() as u16, false, &[sfi, vfi])
}

/// A COFF object with one `.rsrc` section holding the resource tree
/// (type → id → language → data), the way the linker expects it.
fn coff(res: &[(u32, u32, Vec<u8>)], machine: u16, reloc_type: u16) -> Vec<u8> {
    let mut types: Vec<u32> = res.iter().map(|r| r.0).collect();
    types.sort();
    types.dedup();
    let dir = |entries: usize| 16 + 8 * entries;

    // Sizes first, so every offset is known before writing.
    let root_size = dir(types.len());
    let mut type_dirs = 0;
    let mut lang_dirs = 0;
    for t in &types {
        let ids = res.iter().filter(|r| r.0 == *t).count();
        type_dirs += dir(ids);
        lang_dirs += dir(1) * ids;
    }
    let entries_at = root_size + type_dirs + lang_dirs;
    let mut data_at = entries_at + 16 * res.len();

    let mut order: Vec<usize> = (0..res.len()).collect();
    order.sort_by_key(|&i| (res[i].0, res[i].1));

    let mut tree = vec![];
    let header = |v: &mut Vec<u8>, ids: usize| {
        v.extend_from_slice(&[0; 12]); // characteristics, time stamp, version
        v.extend_from_slice(&0u16.to_le_bytes()); // named entries
        v.extend_from_slice(&(ids as u16).to_le_bytes());
    };
    let entry = |v: &mut Vec<u8>, id: u32, offset: usize, subdir: bool| {
        v.extend_from_slice(&id.to_le_bytes());
        v.extend_from_slice(&(offset as u32 | if subdir { 0x8000_0000 } else { 0 }).to_le_bytes());
    };

    // root: one entry per type
    header(&mut tree, types.len());
    let mut at = root_size;
    for t in &types {
        entry(&mut tree, *t, at, true);
        at += dir(res.iter().filter(|r| r.0 == *t).count());
    }
    // one directory per type: one entry per id, pointing to its language directory
    let mut lang_at = root_size + type_dirs;
    for t in &types {
        let ids: Vec<usize> = order.iter().copied().filter(|&i| res[i].0 == *t).collect();
        header(&mut tree, ids.len());
        for &i in &ids {
            entry(&mut tree, res[i].1, lang_at, true);
            lang_at += dir(1);
        }
    }
    // language directories, one data entry each
    for (k, _) in order.iter().enumerate() {
        header(&mut tree, 1);
        entry(&mut tree, LANG, entries_at + 16 * k, false);
    }
    // data entries: the address is filled in by the linker (relocation)
    let mut relocs = vec![];
    let mut blobs = vec![];
    for &i in &order {
        data_at = (data_at + 7) & !7;
        relocs.push(tree.len() as u32);
        tree.extend_from_slice(&(data_at as u32).to_le_bytes());
        tree.extend_from_slice(&(res[i].2.len() as u32).to_le_bytes());
        tree.extend_from_slice(&[0; 8]); // code page, reserved
        blobs.push((data_at, &res[i].2));
        data_at += res[i].2.len();
    }
    for (pos, data) in blobs {
        tree.resize(pos, 0);
        tree.extend_from_slice(data);
    }
    while !tree.len().is_multiple_of(8) {
        tree.push(0);
    }

    let section_at = 20 + 40;
    let relocs_at = section_at + tree.len();
    let symbols_at = relocs_at + 10 * relocs.len();
    let mut o = vec![];
    // file header
    o.extend_from_slice(&machine.to_le_bytes());
    o.extend_from_slice(&1u16.to_le_bytes()); // sections
    o.extend_from_slice(&0u32.to_le_bytes()); // time stamp
    o.extend_from_slice(&(symbols_at as u32).to_le_bytes());
    o.extend_from_slice(&2u32.to_le_bytes()); // symbols: the section and its aux record
    o.extend_from_slice(&0u16.to_le_bytes()); // optional header size
    o.extend_from_slice(&0u16.to_le_bytes()); // characteristics
    // section header
    o.extend_from_slice(b".rsrc\0\0\0");
    o.extend_from_slice(&0u32.to_le_bytes()); // virtual size
    o.extend_from_slice(&0u32.to_le_bytes()); // virtual address
    o.extend_from_slice(&(tree.len() as u32).to_le_bytes());
    o.extend_from_slice(&(section_at as u32).to_le_bytes());
    o.extend_from_slice(&(relocs_at as u32).to_le_bytes());
    o.extend_from_slice(&0u32.to_le_bytes()); // line numbers
    o.extend_from_slice(&(relocs.len() as u16).to_le_bytes());
    o.extend_from_slice(&0u16.to_le_bytes());
    o.extend_from_slice(&0x4030_0040u32.to_le_bytes()); // initialized data, read, align 4
    o.extend_from_slice(&tree);
    for r in &relocs {
        o.extend_from_slice(&r.to_le_bytes());
        o.extend_from_slice(&0u32.to_le_bytes()); // symbol 0: the section
        o.extend_from_slice(&reloc_type.to_le_bytes());
    }
    // symbol: .rsrc, section 1, static, one aux record
    o.extend_from_slice(b".rsrc\0\0\0");
    o.extend_from_slice(&0u32.to_le_bytes());
    o.extend_from_slice(&1u16.to_le_bytes());
    o.extend_from_slice(&0u16.to_le_bytes());
    o.push(3);
    o.push(1);
    // aux record: section length, relocations, line numbers, checksum, number, selection
    o.extend_from_slice(&(tree.len() as u32).to_le_bytes());
    o.extend_from_slice(&(relocs.len() as u16).to_le_bytes());
    o.extend_from_slice(&[0; 12]);
    // string table: just its size
    o.extend_from_slice(&4u32.to_le_bytes());
    o
}
