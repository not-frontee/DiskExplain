//! Windows API calls: disk space, compressed size, registry, .exe version info, opening files,
//! disk type, local time and the console.

use super::*;

#[link(name = "kernel32")]
extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetUserDefaultUILanguage() -> u16;
    fn GetDiskFreeSpaceExW(dir: *const u16, free_caller: *mut u64, total: *mut u64, total_free: *mut u64) -> i32;
    fn GetCompressedFileSizeW(name: *const u16, high: *mut u32) -> u32;
    fn GetFileInformationByHandleEx(h: isize, class: u32, buf: *mut c_void, size: u32) -> i32;
    fn GetVolumePathNameW(path: *const u16, out: *mut u16, len: u32) -> i32;
    fn GetVolumeInformationW(root: *const u16, name: *mut u16, name_len: u32, serial: *mut u32, max_comp: *mut u32, flags: *mut u32, fs: *mut u16, fs_len: u32) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(code: u32);
    fn LoadLibraryW(name: *const u16) -> isize;
    fn GetProcAddress(module: isize, name: *const u8) -> *const c_void;
    fn CreateFileW(name: *const u16, access: u32, share: u32, sa: *const c_void, disposition: u32, flags: u32, template: isize) -> isize;
    fn DeviceIoControl(h: isize, code: u32, inb: *const c_void, insz: u32, outb: *mut c_void, outsz: u32, ret: *mut u32, ov: *mut c_void) -> i32;
    fn CloseHandle(h: isize) -> i32;
    fn GetLocalTime(t: *mut SystemTime16);
    fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    fn GetStdHandle(which: u32) -> isize;
    fn GetConsoleScreenBufferInfo(h: isize, info: *mut ConsoleInfo) -> i32;
}

#[link(name = "ole32")]
extern "system" {
    fn CoTaskMemFree(p: *mut c_void);
}

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

/// The user's folders that OneDrive (or the user) can move away from %USERPROFILE%:
/// (variable name, folder name under %USERPROFILE%, known-folder id).
const KNOWN_FOLDERS: [(&str, &str, Guid); 6] = [
    ("DOCUMENTS", "Documents", Guid(0xFDD39AD0, 0x238F, 0x46AF, [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7])),
    ("VIDEOS", "Videos", Guid(0x18989B1D, 0x99B5, 0x455B, [0x84, 0x1C, 0xAB, 0x7C, 0x74, 0xE4, 0xDD, 0xFC])),
    ("PICTURES", "Pictures", Guid(0x33E28130, 0x4E1E, 0x4676, [0x83, 0x5A, 0x98, 0x39, 0x5C, 0x3B, 0xC3, 0xBB])),
    ("MUSIC", "Music", Guid(0x4BD8D571, 0x6D19, 0x48D3, [0xBE, 0x97, 0x42, 0x22, 0x20, 0x08, 0x0E, 0x43])),
    ("DOWNLOADS", "Downloads", Guid(0x374DE290, 0x123F, 0x4565, [0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7B])),
    ("DESKTOP", "Desktop", Guid(0xB4BFCC3A, 0xDB2C, 0x424C, [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41])),
];

/// Where Windows really keeps the current user's Documents, Videos… (variable name, folder name, path).
pub(crate) fn known_folders() -> Vec<(&'static str, &'static str, String)> {
    let mut out = vec![];
    for (var, name, id) in &KNOWN_FOLDERS {
        let mut p: *mut u16 = std::ptr::null_mut();
        let hr = unsafe { SHGetKnownFolderPath(id, 0, 0, &mut p) };
        if hr == 0 && !p.is_null() {
            let mut n = 0;
            while unsafe { *p.add(n) } != 0 {
                n += 1;
            }
            let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) });
            out.push((*var, *name, s));
        }
        if !p.is_null() {
            unsafe { CoTaskMemFree(p as *mut c_void) };
        }
    }
    out
}

#[repr(C)]
#[derive(Default)]
struct ConsoleInfo {
    size: [i16; 2],
    cursor: [i16; 2],
    attributes: u16,
    window: [i16; 4], // left, top, right, bottom
    max_window: [i16; 2],
}
#[link(name = "shell32")]
extern "system" {
    fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: isize, path: *mut *mut u16) -> i32;
    fn IsUserAnAdmin() -> i32;
    fn ShellExecuteW(hwnd: isize, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
}
#[link(name = "advapi32")]
extern "system" {
    fn RegOpenKeyExW(key: isize, sub: *const u16, opts: u32, sam: u32, out: *mut isize) -> i32;
    fn RegEnumKeyExW(key: isize, index: u32, name: *mut u16, cch: *mut u32, reserved: *mut u32, class: *mut u16, cch_class: *mut u32, ft: *mut u64) -> i32;
    fn RegQueryValueExW(key: isize, name: *const u16, reserved: *mut u32, typ: *mut u32, data: *mut u8, cb: *mut u32) -> i32;
    fn RegCloseKey(key: isize) -> i32;
    fn RegCreateKeyExW(key: isize, sub: *const u16, reserved: u32, class: *const u16, opts: u32, sam: u32, sa: *const c_void, out: *mut isize, disp: *mut u32) -> i32;
    fn RegSetValueExW(key: isize, name: *const u16, reserved: u32, typ: u32, data: *const u8, cb: u32) -> i32;
    fn RegDeleteTreeW(key: isize, sub: *const u16) -> i32;
}
#[link(name = "bcrypt")]
extern "system" {
    fn BCryptGenRandom(alg: isize, buf: *mut u8, len: u32, flags: u32) -> i32;
}

const SW_SHOWNORMAL: i32 = 1;
const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 2;
const FILE_SHARE_READ_WRITE: u32 = 1 | 2;
const OPEN_EXISTING: u32 = 3;
const INVALID_HANDLE: isize = -1;
const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
const STORAGE_DEVICE_SEEK_PENALTY_PROPERTY: u32 = 7;
const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;
const KEY_READ: u32 = 0x20019;
const KEY_WRITE: u32 = 0x20006;
const ERROR_FILE_NOT_FOUND: i32 = 2;
const KEY_WOW64_64KEY: u32 = 0x100;
const KEY_WOW64_32KEY: u32 = 0x200;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Path with the \\?\ prefix, so paths longer than 260 characters work in raw WinAPI calls.
pub(crate) fn to_ext(p: &str) -> String {
    if p.starts_with("\\\\?\\") {
        p.to_string()
    } else if let Some(rest) = p.strip_prefix("\\\\") {
        format!("\\\\?\\UNC\\{}", rest)
    } else {
        format!("\\\\?\\{}", p)
    }
}

/// Real on-disk size of compressed files (NTFS compression, CompactOS / WOF) and sparse ones (.vhdx and the like).
pub(crate) fn allocated_size(path: &str) -> Option<u64> {
    let w = wide(&to_ext(path));
    let mut high = 0u32;
    unsafe {
        SetLastError(0);
        let low = GetCompressedFileSizeW(w.as_ptr(), &mut high);
        if low == 0xFFFF_FFFF && GetLastError() != 0 {
            return None;
        }
        Some(((high as u64) << 32) + low as u64)
    }
}

// ───────────────────── listing a folder with file ids and sizes on disk ─────────────────────

/// One entry of a folder listing.
pub(crate) struct RawEnt {
    pub(crate) name: String,
    pub(crate) attrs: u32,
    /// the reparse tag when the entry is a reparse point (symlink, junction, compressed by WOF…)
    pub(crate) tag: u32,
    /// logical size (as in Properties)
    pub(crate) len: u64,
    /// space allocated on disk (whole clusters; 0 for tiny files kept inside the MFT)
    pub(crate) alloc: u64,
    /// the file id on its volume (0 = unknown); hard links of one file share it
    pub(crate) id: u64,
}

impl RawEnt {
    pub(crate) fn is_dir(&self) -> bool {
        self.attrs & FA_DIRECTORY != 0
    }
    /// Symlinks, junctions and mount points (name surrogates) are not followed.
    pub(crate) fn is_link(&self) -> bool {
        self.attrs & FA_REPARSE_POINT != 0 && self.tag & 0x2000_0000 != 0
    }
}

pub(crate) enum Listing {
    /// the entries, and false when the listing broke off before the end of the folder
    Entries(Vec<RawEnt>, bool),
    /// the folder cannot be opened (no access, gone…)
    Denied,
    /// the file system cannot list with ids (some network or old drives): use std::fs instead
    Unsupported,
}

const FILE_LIST_DIRECTORY: u32 = 1;
const FILE_SHARE_ALL: u32 = 1 | 2 | 4;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const FILE_ID_BOTH_DIRECTORY_INFO: u32 = 10;
const FILE_ID_BOTH_DIRECTORY_RESTART_INFO: u32 = 11;
const FILE_ID_EXTD_DIRECTORY_INFO: u32 = 19;
const FILE_ID_EXTD_DIRECTORY_RESTART_INFO: u32 = 20;
const ERROR_NO_MORE_FILES: u32 = 18;

fn rd_u32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn rd_u64(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// Lists a folder with the file id and the allocated size of every entry, without opening the
/// files (FILE_ID_EXTD_DIR_INFO, or FILE_ID_BOTH_DIR_INFO where that is not supported).
/// An error in the middle of the listing ends it: the entries so far are returned, marked incomplete.
pub(crate) fn list_dir(path: &str) -> Listing {
    let w = wide(&to_ext(path));
    let h = unsafe { CreateFileW(w.as_ptr(), FILE_LIST_DIRECTORY, FILE_SHARE_ALL, std::ptr::null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, 0) };
    if h == INVALID_HANDLE || h == 0 {
        return Listing::Denied;
    }
    let mut out = vec![];
    let mut buf = vec![0u64; 8192]; // 64 KB, 8-byte aligned
    let mut extd = true;
    let mut first = true;
    let mut complete = true;
    loop {
        let class = match (extd, first) {
            (true, true) => FILE_ID_EXTD_DIRECTORY_RESTART_INFO,
            (true, false) => FILE_ID_EXTD_DIRECTORY_INFO,
            (false, true) => FILE_ID_BOTH_DIRECTORY_RESTART_INFO,
            (false, false) => FILE_ID_BOTH_DIRECTORY_INFO,
        };
        let ok = unsafe { GetFileInformationByHandleEx(h, class, buf.as_mut_ptr() as *mut c_void, (buf.len() * 8) as u32) };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err == ERROR_NO_MORE_FILES {
                break;
            }
            if first && extd {
                extd = false; // older file systems: the 64-bit id variant
                continue;
            }
            if first {
                unsafe { CloseHandle(h) };
                return Listing::Unsupported;
            }
            complete = false;
            break;
        }
        first = false;
        let b: &[u8] = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, buf.len() * 8) };
        let mut off = 0usize;
        loop {
            let name_at = if extd { 88 } else { 104 };
            if off + name_at > b.len() {
                break;
            }
            let e = &b[off..];
            let next = rd_u32(e, 0) as usize;
            let name_len = rd_u32(e, 60) as usize;
            if name_at + name_len > e.len() {
                break;
            }
            let attrs = rd_u32(e, 56);
            // FILE_ID_BOTH_DIR_INFO has no tag field: for reparse points EaSize holds the tag
            let tag = if attrs & FA_REPARSE_POINT == 0 { 0 } else if extd { rd_u32(e, 68) } else { rd_u32(e, 64) };
            let id = if extd {
                let (lo, hi) = (rd_u64(e, 72), rd_u64(e, 80));
                lo ^ hi.wrapping_mul(0x9E37_79B9_7F4A_7C15) // NTFS ids are 64-bit (hi = 0); ReFS ones are folded
            } else {
                rd_u64(e, 96)
            };
            let units: Vec<u16> = e[name_at..name_at + name_len].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            let name = String::from_utf16_lossy(&units);
            if name != "." && name != ".." {
                out.push(RawEnt { name, attrs, tag, len: rd_u64(e, 40), alloc: rd_u64(e, 48), id });
            }
            if next == 0 {
                break;
            }
            off += next;
        }
    }
    unsafe { CloseHandle(h) };
    Listing::Entries(out, complete)
}

/// true when file ids on the volume of `path` identify a file (NTFS, ReFS): only there hard links
/// are recognized by their id.
pub(crate) fn has_file_ids(path: &str) -> bool {
    let w = wide(path);
    let mut vol = [0u16; 1024];
    let mut fs_name = [0u16; 64];
    unsafe {
        if GetVolumePathNameW(w.as_ptr(), vol.as_mut_ptr(), vol.len() as u32) == 0 {
            return false;
        }
        if GetVolumeInformationW(vol.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), fs_name.as_mut_ptr(), fs_name.len() as u32) == 0 {
            return false;
        }
    }
    let n = fs_name.iter().position(|c| *c == 0).unwrap_or(fs_name.len());
    let fs = String::from_utf16_lossy(&fs_name[..n]).to_uppercase();
    fs == "NTFS" || fs == "REFS"
}

/// Opens a file, folder or URL with its default handler.
pub(crate) fn shell_open(target: &str) -> bool {
    let (op, f) = (wide("open"), wide(target));
    unsafe { ShellExecuteW(0, op.as_ptr(), f.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) > 32 }
}

/// 24 random bytes as hex, for the page's token.
pub(crate) fn random_token() -> String {
    let mut b = [0u8; 24];
    if unsafe { BCryptGenRandom(0, b.as_mut_ptr(), b.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) } != 0 {
        // practically never happens: fall back to the standard library's randomly keyed hasher
        use std::hash::{BuildHasher, Hasher};
        let rs = std::collections::hash_map::RandomState::new();
        for (i, chunk) in b.chunks_mut(8).enumerate() {
            let mut h = rs.build_hasher();
            h.write_usize(i);
            chunk.copy_from_slice(&h.finish().to_le_bytes()[..chunk.len()]);
        }
    }
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

// ─────────────── .exe version info (version.dll, loaded at run time) ───────────────
// The GNU toolchain has no import library for version.dll, so the three functions are looked up.

type GetFileVersionInfoSizeWFn = unsafe extern "system" fn(*const u16, *mut u32) -> u32;
type GetFileVersionInfoWFn = unsafe extern "system" fn(*const u16, u32, u32, *mut c_void) -> i32;
type VerQueryValueWFn = unsafe extern "system" fn(*const c_void, *const u16, *mut *mut c_void, *mut u32) -> i32;

struct VersionApi {
    size: GetFileVersionInfoSizeWFn,
    info: GetFileVersionInfoWFn,
    query: VerQueryValueWFn,
}

fn version_api() -> Option<&'static VersionApi> {
    static API: std::sync::OnceLock<Option<VersionApi>> = std::sync::OnceLock::new();
    API.get_or_init(|| unsafe {
        let m = LoadLibraryW(wide("version.dll").as_ptr());
        if m == 0 {
            return None;
        }
        let f = |n: &[u8]| GetProcAddress(m, n.as_ptr());
        let (a, b, c) = (f(b"GetFileVersionInfoSizeW\0"), f(b"GetFileVersionInfoW\0"), f(b"VerQueryValueW\0"));
        if a.is_null() || b.is_null() || c.is_null() {
            return None;
        }
        Some(VersionApi {
            size: std::mem::transmute::<*const c_void, GetFileVersionInfoSizeWFn>(a),
            info: std::mem::transmute::<*const c_void, GetFileVersionInfoWFn>(b),
            query: std::mem::transmute::<*const c_void, VerQueryValueWFn>(c),
        })
    })
    .as_ref()
}

/// ProductName / CompanyName / FileDescription from the .exe resources.
pub(crate) fn exe_version_info(path: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(api) = version_api() else { return out };
    let w = wide(&to_ext(path));
    unsafe {
        let size = (api.size)(w.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return out;
        }
        let mut buf = vec![0u8; size as usize];
        if (api.info)(w.as_ptr(), 0, size, buf.as_mut_ptr() as *mut c_void) == 0 {
            return out;
        }
        let blk = buf.as_ptr() as *const c_void;
        let (mut lp, mut ln): (*mut c_void, u32) = (std::ptr::null_mut(), 0);
        // the languages the file declares, then the usual English and Russian ones
        let mut cps: Vec<(u16, u16)> = vec![];
        if (api.query)(blk, wide("\\VarFileInfo\\Translation").as_ptr(), &mut lp, &mut ln) != 0 && ln >= 4 && !lp.is_null() {
            let raw = std::slice::from_raw_parts(lp as *const u16, (ln / 2) as usize);
            for pair in raw.as_chunks::<2>().0 {
                cps.push((pair[0], pair[1]));
            }
        }
        cps.extend([(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0419, 0x04B0)]);
        for key in ["ProductName", "CompanyName", "FileDescription"] {
            for (lang, cp) in &cps {
                let q = wide(&format!("\\StringFileInfo\\{:04x}{:04x}\\{}", lang, cp, key));
                if (api.query)(blk, q.as_ptr(), &mut lp, &mut ln) != 0 && ln > 1 && !lp.is_null() {
                    let s = std::slice::from_raw_parts(lp as *const u16, (ln - 1) as usize);
                    let s = s.split(|c| *c == 0).next().unwrap_or(&[]);
                    let v = String::from_utf16_lossy(s).trim().to_string();
                    if !v.is_empty() {
                        out.insert(key.to_string(), v);
                        break;
                    }
                }
            }
        }
    }
    out
}

// ───────────────────── installed programs (registry) ─────────────────────

/// A REG_SZ / REG_EXPAND_SZ value (variables not expanded), or "".
fn reg_string(key: isize, name: &str) -> String {
    let n = wide(name);
    let (mut typ, mut cb) = (0u32, 0u32);
    unsafe {
        if RegQueryValueExW(key, n.as_ptr(), std::ptr::null_mut(), &mut typ, std::ptr::null_mut(), &mut cb) != 0
            || (typ != REG_SZ && typ != REG_EXPAND_SZ)
        {
            return String::new();
        }
        let mut buf = vec![0u16; cb as usize / 2 + 1];
        let mut cb2 = (buf.len() * 2) as u32;
        if RegQueryValueExW(key, n.as_ptr(), std::ptr::null_mut(), &mut typ, buf.as_mut_ptr() as *mut u8, &mut cb2) != 0 {
            return String::new();
        }
        buf.truncate(cb2 as usize / 2);
        let s = buf.split(|c| *c == 0).next().unwrap_or(&[]);
        String::from_utf16_lossy(s).trim().to_string()
    }
}

/// The folder of an installed program: InstallLocation, else the folder of its DisplayIcon.
fn install_folder(location: &str, icon: &str) -> String {
    let loc = location.trim_matches('"');
    if !loc.is_empty() || icon.is_empty() {
        return loc.to_string();
    }
    let ic = icon.split(',').next().unwrap_or("").trim().trim_matches('"').replace('/', "\\");
    let il = ic.to_lowercase();
    if !(il.ends_with(".exe") || il.ends_with(".ico") || il.ends_with(".dll")) {
        return String::new();
    }
    let mut dir = ic.rfind('\\').map(|j| ic[..j].to_string()).unwrap_or_default();
    if dir.len() == 2 && dir.ends_with(':') {
        dir.push('\\');
    }
    dir
}

/// Installed programs from the registry: [(normalized folder, name, publisher)].
pub(crate) fn read_installed_programs() -> Vec<(String, String, String)> {
    let sub = wide("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall");
    let sources = [(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY), (HKEY_CURRENT_USER, 0)];
    // installers, caches and Windows itself are not "the folder of a program"
    let bad_parts = ["\\windows\\", "\\installer", "package cache", "\\{", "\\system32"];
    let (mut res, mut seen) = (vec![], HashSet::new());
    for (hive, flag) in sources {
        let mut root = 0isize;
        if unsafe { RegOpenKeyExW(hive, sub.as_ptr(), 0, KEY_READ | flag, &mut root) } != 0 {
            continue;
        }
        for i in 0u32.. {
            let mut name = [0u16; 512];
            let mut cch = name.len() as u32;
            let rc = unsafe { RegEnumKeyExW(root, i, name.as_mut_ptr(), &mut cch, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
            if rc != 0 {
                break; // no more keys (or an error: stop)
            }
            let mut kn: Vec<u16> = name[..cch as usize].to_vec();
            kn.push(0);
            let mut k = 0isize;
            if unsafe { RegOpenKeyExW(root, kn.as_ptr(), 0, KEY_READ | flag, &mut k) } != 0 {
                continue;
            }
            let dn = reg_string(k, "DisplayName");
            let publisher = reg_string(k, "Publisher");
            let loc = install_folder(&reg_string(k, "InstallLocation"), &reg_string(k, "DisplayIcon"));
            unsafe { RegCloseKey(k) };
            if dn.is_empty() || loc.chars().count() < 4 {
                continue;
            }
            let nl = norm(&loc).trim_end_matches('\\').to_string();
            let nls = format!("{}\\", nl);
            if bad_parts.iter().any(|b| nls.contains(b)) || ncomp(&nl) < 2 || !seen.insert((nl.clone(), dn.clone())) {
                continue;
            }
            res.push((nl, dn, publisher));
        }
        unsafe { RegCloseKey(root) };
    }
    res
}

// ───────────────────── right-click menu (current user) ─────────────────────

const MENU_KEYS: [&str; 2] = ["Software\\Classes\\Directory\\shell\\DiskExplain", "Software\\Classes\\Drive\\shell\\DiskExplain"];

/// Writes one REG_SZ value (name None = the key's default value) under HKEY_CURRENT_USER.
fn reg_set(path: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    let (p, v) = (wide(path), wide(value));
    let n = name.map(wide);
    let mut k = 0isize;
    unsafe {
        let rc = RegCreateKeyExW(HKEY_CURRENT_USER, p.as_ptr(), 0, std::ptr::null(), 0, KEY_WRITE, std::ptr::null(), &mut k, std::ptr::null_mut());
        if rc != 0 {
            return Err(format!("{}: error {}", path, rc));
        }
        let rc = RegSetValueExW(k, n.as_ref().map(|x| x.as_ptr()).unwrap_or(std::ptr::null()), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32);
        RegCloseKey(k);
        if rc != 0 {
            return Err(format!("{}: error {}", path, rc));
        }
    }
    Ok(())
}

/// The command Explorer runs: the folder or drive is passed as %V.
pub(crate) fn menu_command(exe: &str) -> String {
    format!("\"{}\" \"%V\"", exe)
}

pub(crate) fn install_context_menu(exe: &str, label: &str) -> Result<(), String> {
    for key in MENU_KEYS {
        reg_set(key, None, label)?;
        reg_set(key, Some("Icon"), exe)?;
        reg_set(&format!("{}\\command", key), None, &menu_command(exe))?;
    }
    Ok(())
}

pub(crate) fn uninstall_context_menu() -> Result<(), String> {
    for key in MENU_KEYS {
        let rc = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(key).as_ptr()) };
        if rc != 0 && rc != ERROR_FILE_NOT_FOUND {
            return Err(format!("{}: error {}", key, rc));
        }
    }
    Ok(())
}

/// Local fixed drives ("C:\\", "D:\\"…): no network, removable or optical drives.
pub(crate) fn fixed_drives() -> Vec<String> {
    const DRIVE_FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i) as char))
        .filter(|d| unsafe { GetDriveTypeW(wide(d).as_ptr()) } == DRIVE_FIXED && Path::new(d).is_dir())
        .collect()
}

// ───────────────────────────── system ─────────────────────────────

/// (total, used, free) bytes of the drive of `root`.
pub(crate) fn disk_usage(root: &str) -> Option<(u64, u64, u64)> {
    let (mut _avail, mut total, mut free) = (0u64, 0u64, 0u64);
    let ok = unsafe { GetDiskFreeSpaceExW(wide(root).as_ptr(), &mut _avail, &mut total, &mut free) };
    if ok != 0 { Some((total, total.saturating_sub(free), free)) } else { None }
}

pub(crate) fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

/// Two-letter code of the Windows display language.
pub(crate) fn system_ui_language() -> &'static str {
    match unsafe { GetUserDefaultUILanguage() } & 0x3ff {
        0x19 => "ru", 0x09 => "en", 0x22 => "uk", 0x07 => "de", 0x0a => "es", 0x0c => "fr",
        _ => "",
    }
}

/// true when the drive of `root` is a spinning disk (seek penalty): several threads would only
/// make the disk head jump around. None when Windows cannot tell (network drives and the like).
pub(crate) fn has_seek_penalty(root: &str) -> Option<bool> {
    let b = root.as_bytes();
    if b.len() < 2 || b[1] != b':' || !b[0].is_ascii_alphabetic() {
        return None;
    }
    let vol = wide(&format!("\\\\.\\{}:", b[0] as char));
    #[repr(C)]
    struct Query { property_id: u32, query_type: u32, extra: [u8; 4] }
    #[repr(C)]
    struct Penalty { version: u32, size: u32, incurs: u8, _pad: [u8; 3] }
    unsafe {
        // access 0: only asks about the device, needs no administrator rights
        let h = CreateFileW(vol.as_ptr(), 0, FILE_SHARE_READ_WRITE, std::ptr::null(), OPEN_EXISTING, 0, 0);
        if h == INVALID_HANDLE || h == 0 {
            return None;
        }
        let q = Query { property_id: STORAGE_DEVICE_SEEK_PENALTY_PROPERTY, query_type: 0, extra: [0; 4] };
        let mut out = Penalty { version: 0, size: 0, incurs: 0, _pad: [0; 3] };
        let mut ret = 0u32;
        let ok = DeviceIoControl(h, IOCTL_STORAGE_QUERY_PROPERTY, &q as *const _ as *const c_void, std::mem::size_of::<Query>() as u32,
            &mut out as *mut _ as *mut c_void, std::mem::size_of::<Penalty>() as u32, &mut ret, std::ptr::null_mut());
        CloseHandle(h);
        if ok == 0 || ret < 9 {
            return None;
        }
        Some(out.incurs != 0)
    }
}

#[repr(C)]
#[derive(Default)]
struct SystemTime16 { y: u16, mo: u16, dow: u16, d: u16, h: u16, mi: u16, s: u16, ms: u16 }

/// Local time as YYYY-MM-DD_HHMMSS (report file names, history).
pub(crate) fn local_stamp() -> String {
    let mut t = SystemTime16::default();
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02}_{:02}{:02}{:02}", t.y, t.mo, t.d, t.h, t.mi, t.s)
}

/// true when this process owns its console window, i.e. it was started by a double-click
/// (or drag and drop) and the window would vanish as soon as the program exits.
/// Width of the console window in characters (None when the output is not a console).
pub(crate) fn console_width() -> Option<usize> {
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    let mut info = ConsoleInfo::default();
    let ok = unsafe { GetConsoleScreenBufferInfo(GetStdHandle(STD_ERROR_HANDLE), &mut info) };
    let w = info.window[2] as i32 - info.window[0] as i32 + 1;
    (ok != 0 && w > 0).then_some(w as usize)
}

pub(crate) fn own_console() -> bool {
    let mut ids = [0u32; 4];
    unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) == 1 }
}
