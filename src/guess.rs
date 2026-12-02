//! Guessing what an unknown folder is.

use super::*;

// ───────────────────── guessing unknown folders ─────────────────────

pub(crate) const EXT_GROUPS: &[(&str, &str)] = &[
    ("video", ".mp4 .mkv .mov .avi .webm .flv .ts .m2ts .wmv .mts"),
    ("images", ".jpg .jpeg .png .heic .raw .cr2 .cr3 .nef .arw .dng .psd .tif .tiff .webp .gif .bmp"),
    ("audio", ".mp3 .flac .wav .m4a .ogg .aac .opus .wma"),
    ("archives", ".zip .rar .7z .tar .gz .xz .iso .img .zst"),
    ("vdisks", ".vhdx .vhd .vmdk .vdi .qcow2 .avhdx"),
    ("game", ".pak .ucas .utoc .vpk .bundle .assets .arc .forge .rpf .bsa .ba2 .wad .bnk .pck .cpk .resources .sound .big .dat .bk2 .vfs .ress .gcf .bdt .rgssad .wem"),
    ("models", ".gguf .safetensors .ckpt .pt .pth .onnx .ggml .h5"),
    ("programs", ".exe .dll .sys .so .pyd .node .jar .msix .appx"),
    ("installers", ".msi .msp .cab .msu .esd .wim"),
    ("db", ".db .sqlite .ldb .log .etl .edb .mdf .ndf .ost .pst"),
    ("docs", ".pdf .docx .doc .xlsx .xls .pptx .ppt .odt .txt .epub"),
    ("dumps", ".dmp .hdmp .mdmp"),
    ("temp", ".tmp .temp .part .crdownload"),
    ("code", ".js .ts .py .pyc .java .class .cs .cpp .h .lib .pdb .obj .o .a .rlib"),
    ("backups", ".bak .backup .old .bkf .mrimg .tib .tibx .adi .vbk .vib"),
];

pub(crate) const KEYWORDS: &[(&str, &str)] = &[
    ("steam", "steam"), ("epic", "epic"), ("game", "game"), ("minecraft", "minecraft"), ("backup", "backup"),
    ("cache", "cache"), ("temp", "temp"), ("log", "log"), ("dump", "dump"), ("models", "models"), ("ollama", "ollama"),
    ("unity", "unity"), ("unreal", "unreal"), ("docker", "docker"), ("android", "android"), ("nvidia", "nvidia"),
    ("amd", "amd"), ("adobe", "adobe"), ("autodesk", "autodesk"), ("jetbrains", "jetbrains"), ("yandex", "yandex"),
    ("google", "google"), ("microsoft", "microsoft"), ("razer", "razer"), ("logitech", "logitech"),
    ("battle.net", "battlenet"), ("blizzard", "blizzard"), ("riot", "riot"), ("ubisoft", "ubisoft"),
    ("rockstar", "rockstar"), ("wargaming", "wargaming"), ("lesta", "lesta"), ("vk", "vk"), ("1c", "1c"),
    ("kaspersky", "kaspersky"), ("davinci", "davinci"), ("blackmagic", "blackmagic"), ("obs", "obs"),
    ("shadowplay", "shadowplay"), ("claude", "claude"), ("anthropic", "anthropic"), ("openai", "openai"),
    ("cursor", "cursor"), ("python", "python"), ("node", "node"), ("java", "java"), ("vm", "vm"), ("wsl", "wsl"),
    ("photos", "photos"), ("video", "video"),
];

#[derive(Default)]
pub(crate) struct Facts {
    pub(crate) exact: Vec<(String, String)>,
    pub(crate) owner: Vec<(String, String)>,
    pub(crate) inside: Vec<(String, String)>,
    pub(crate) ctx: Option<&'static str>,
    pub(crate) name: String,
    pub(crate) exe: Option<(String, Option<String>, Option<String>)>,
    pub(crate) groups: Vec<(String, u64)>,
    pub(crate) types: Vec<(String, u64)>,
    pub(crate) biggest: Vec<(String, u64)>,
    pub(crate) hints: Vec<&'static str>,
    pub(crate) dominant: Option<String>,
}

pub(crate) struct Sample {
    pub(crate) ext: Vec<(String, u64)>, // sorted by size, largest first
    pub(crate) biggest: Vec<(u64, String)>,
    pub(crate) exes: Vec<(u64, usize, String)>,
}

/// A quick second walk of an unknown folder: file types, largest files, .exe files.
pub(crate) fn sample_dir(path: &str, limit: u32) -> Sample {
    let mut ext: HashMap<String, u64> = HashMap::new();
    let mut ext_order: Vec<String> = vec![];
    let mut biggest: Vec<(u64, String)> = vec![];
    let mut exes: Vec<(u64, usize, String)> = vec![];
    let mut stack = vec![(PathBuf::from(path), 0usize)];
    let mut seen = 0u32;
    while let Some((p, d)) = stack.pop() {
        if seen >= limit {
            break;
        }
        let Ok(rd) = fs::read_dir(&p) else { continue };
        for de in rd.map_while(Result::ok) {
            seen += 1;
            let Ok(ft) = de.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push((de.path(), d + 1));
                continue;
            }
            let Ok(md) = de.metadata() else { continue };
            if md.file_attributes() & FA_CLOUD != 0 {
                continue;
            }
            let fname = de.file_name().to_string_lossy().to_string();
            let e = match fname.rfind('.') {
                Some(i) if i > 0 && !fname[..i].chars().all(|c| c == '.') => fname[i..].to_lowercase(),
                _ => String::new(),
            };
            let full = de.path().to_string_lossy().to_string();
            if e == ".exe" && d <= 3 {
                exes.push((md.len(), d, full.clone()));
            }
            if !ext.contains_key(&e) {
                ext_order.push(e.clone());
            }
            *ext.entry(e).or_insert(0) += md.len();
            biggest.push((md.len(), full));
            if biggest.len() > 40 {
                biggest.sort_by(|a, b| b.cmp(a));
                biggest.truncate(10);
            }
        }
    }
    biggest.sort_by(|a, b| b.cmp(a));
    biggest.truncate(5);
    exes.sort_by_key(|a| (a.1, std::cmp::Reverse(a.0)));
    exes.truncate(6);
    // like Counter.most_common: by size, ties keep first-seen order
    let mut ev: Vec<(String, u64)> = ext_order.into_iter().map(|e| { let s = ext[&e]; (e, s) }).collect();
    ev.sort_by_key(|e| std::cmp::Reverse(e.1));
    Sample { ext: ev, biggest, exes }
}

pub(crate) fn ext_group(e: &str) -> &'static str {
    if e.is_empty() {
        return "other";
    }
    EXT_GROUPS.iter().find(|(_, list)| list.split(' ').any(|x| x == e)).map(|(g, _)| *g).unwrap_or("other")
}

pub(crate) fn base_name(p: &str) -> String {
    p.trim_end_matches('\\').rsplit('\\').next().unwrap_or(p).to_string()
}

pub(crate) struct Guesser {
    pub(crate) programs: Vec<(String, String, String)>,
    pub(crate) anchors: Vec<(String, &'static str)>,
    pub(crate) other_homes: Vec<String>,
    pub(crate) sysdrive: String,
    /// the scanned folder (normalized): what is above it says nothing about the folders inside
    pub(crate) root: String,
}

impl Guesser {
    pub(crate) fn new(profiles: &[Profile], root: &str) -> Guesser {
        Guesser::with_programs(profiles, read_installed_programs(), root)
    }

    pub(crate) fn with_programs(profiles: &[Profile], programs: Vec<(String, String, String)>, root: &str) -> Guesser {
        let cur = &profiles[0];
        let mut anchors: Vec<(String, &'static str)> = vec![];
        let mut add = |v: Option<&String>, suffix: &str, kind: &'static str| {
            if let Some(v) = v {
                anchors.push((norm(&format!("{}{}", v, suffix)), kind));
            }
        };
        add(cur.get("PROGRAMFILES"), "", "pf");
        add(cur.get("PROGRAMFILES(X86)"), "", "pf");
        add(cur.get("PROGRAMW6432"), "", "pf");
        // Common Files is shared by many programs: "…\Common Files\Avid" is Avid's, not "Common Files"
        add(cur.get("PROGRAMFILES"), "\\Common Files", "pf");
        add(cur.get("PROGRAMFILES(X86)"), "\\Common Files", "pf");
        add(cur.get("LOCALAPPDATA"), "\\Programs", "localprog");
        add(cur.get("LOCALAPPDATA"), "\\Packages", "packages");
        add(cur.get("LOCALAPPDATA"), "", "local");
        add(cur.get("APPDATA"), "", "roaming");
        add(cur.get("USERPROFILE"), "\\AppData\\LocalLow", "locallow");
        add(cur.get("PROGRAMDATA"), "", "programdata");
        add(cur.get("WINDIR"), "", "windows");
        add(cur.get("USERPROFILE"), "", "home");
        anchors.sort_by_key(|a| std::cmp::Reverse(a.0.len())); // the deepest place wins
        Guesser {
            programs,
            anchors,
            other_homes: profiles[1..].iter().filter_map(|p| p.get("USERPROFILE").map(|s| norm(s))).collect(),
            sysdrive: norm(&format!("{}\\", cur.get("SYSTEMDRIVE").cloned().unwrap_or_else(|| "C:".into()))),
            root: norm(root),
        }
    }

    /// Where the folder's "own" part of the path starts (byte offset in the normalized path):
    /// after the scanned folder, a known place (Program Files, AppData\Local…) or a user profile,
    /// whichever is deepest. "C:\Users\Gamer\AppData\Local\Foo" → "foo", so the user name
    /// "Gamer" does not suggest a game.
    pub(crate) fn own_start(&self, np: &str) -> usize {
        let after = |p: &str| if is_under(np, p) && np != p.trim_end_matches('\\') { p.trim_end_matches('\\').len() + 1 } else { 0 };
        let mut start = after(&self.root);
        for (a, _) in &self.anchors {
            start = start.max(after(a));
        }
        for h in &self.other_homes {
            start = start.max(after(h));
        }
        start.min(np.len())
    }

    /// (context kind, program name) from where the folder lives.
    pub(crate) fn context(&self, path: &str) -> (Option<&'static str>, String) {
        let np = norm(path);
        if let Some(h) = self.other_homes.iter().find(|h| is_under(&np, h)) {
            return (Some("other_profile"), base_name(h));
        }
        if let Some((anchor, kind)) = self.anchors.iter().find(|(a, _)| is_under(&np, a) && np != *a) {
            // scanning a folder inside the anchor: the name is the first folder below the scan root
            let base = if self.root.len() > anchor.len() && is_under(&np, &self.root) && np != self.root { &self.root } else { anchor };
            let rest = path.get(base.trim_end_matches('\\').len() + 1..).unwrap_or("");
            let first = if rest.is_empty() { base_name(path) } else { rest.split('\\').next().unwrap_or("").to_string() };
            let kind = if *kind == "home" && first.starts_with('.') { "home_hidden" } else { *kind };
            return (Some(kind), first);
        }
        if parent_of(&np).map(|p| norm(&format!("{}\\", p))) == Some(self.sysdrive.clone()) {
            return (Some("root"), base_name(path));
        }
        (None, base_name(path))
    }

    pub(crate) fn collect(&self, path: &str) -> Facts {
        let np = norm(path);
        let mut f = Facts::default();
        for (loc, dn, publisher) in &self.programs {
            let x = (dn.clone(), publisher.clone());
            if *loc == np {
                f.exact.push(x);
            } else if is_under(loc, &np) {
                f.inside.push(x);
            } else if is_under(&np, loc) {
                f.owner.push(x);
            }
        }
        let (ctx, name) = self.context(path);
        f.ctx = ctx;
        f.name = if name.is_empty() { base_name(path) } else { name };
        let smp = sample_dir(path, 60000);
        for (_, _, exe_path) in smp.exes.iter().take(3) {
            let info = exe_version_info(exe_path);
            let prod = info.get("ProductName").or_else(|| info.get("FileDescription")).cloned();
            let comp = info.get("CompanyName").cloned();
            if prod.is_some() || comp.is_some() {
                f.exe = Some((base_name(exe_path), prod, comp));
                break;
            }
        }
        let total: u64 = smp.ext.iter().map(|x| x.1).sum::<u64>().max(1);
        let mut groups: Vec<(String, u64)> = vec![];
        for (e, s) in &smp.ext {
            let g = ext_group(e);
            match groups.iter_mut().find(|x| x.0 == g) {
                Some(x) => x.1 += s,
                None => groups.push((g.to_string(), *s)),
            }
        }
        groups.sort_by_key(|g| std::cmp::Reverse(g.1));
        f.dominant = groups.first().filter(|x| x.0 != "other" && x.1 * 2 > total).map(|x| x.0.clone());
        f.groups = groups.iter().take(4).map(|(g, s)| (g.clone(), s * 100 / total)).filter(|(_, p)| *p >= 5).collect();
        f.types = smp.ext.iter().take(4).cloned().collect();
        f.biggest = smp.biggest.iter().take(3).filter(|(s, _)| *s >= 50 * MB).map(|(s, p)| (base_name(p), *s)).collect();
        // hints come only from the folder's own part of the path (see own_start)
        let low = &np[self.own_start(&np)..];
        let mut hints: Vec<&'static str> = vec![];
        for (kw, id) in KEYWORDS {
            let mut from = 0;
            while let Some(i) = low[from..].find(*kw) {
                let at = from + i;
                let prev = low[..at].chars().last();
                if prev.map(|c| "\\ ._-".contains(c)).unwrap_or(true) {
                    hints.push(*id);
                    break;
                }
                from = at + kw.len();
            }
        }
        let n = hints.len();
        let mut uniq: Vec<&'static str> = vec![];
        for h in &hints[n.saturating_sub(3)..] {
            if !uniq.contains(h) {
                uniq.push(h);
            }
        }
        f.hints = uniq;
        f
    }

    pub(crate) fn describe(f: &Facts, l: &Lang) -> (String, Vec<String>) {
        let g = |k: &str, v: &[(&str, &str)]| l.t("guess", k, v);
        let prog = |dn: &str, publisher: &str| {
            if !publisher.is_empty() && !dn.to_lowercase().contains(&publisher.to_lowercase()) {
                g("prog_pub", &[("name", dn), ("pub", publisher)])
            } else {
                g("prog", &[("name", dn)])
            }
        };
        let mut ev = vec![];
        let mut head: Option<String> = None;
        if let Some((dn, p)) = f.exact.first() {
            head = Some(g("h_program", &[("name", &prog(dn, p))]));
            let names: Vec<String> = f.exact.iter().take(3).map(|(d, p)| prog(d, p)).collect();
            ev.push(g("reg_exact", &[("names", &names.join(", "))]));
        } else if let Some((dn, p)) = f.owner.first() {
            let name = prog(dn, p);
            head = Some(g("h_part", &[("name", &name)]));
            ev.push(g("reg_owner", &[("name", &name)]));
        }
        if !f.inside.is_empty() {
            let mut names: Vec<String> = vec![];
            for (d, p) in &f.inside {
                let s = prog(d, p);
                if !names.contains(&s) {
                    names.push(s);
                }
            }
            let mut listed = names.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
            if names.len() > 5 {
                listed.push_str(&l.s("guess", "and_more"));
            }
            ev.push(g("reg_inside", &[("names", &listed)]));
            if head.is_none() {
                head = Some(g("h_programs", &[("names", &names.iter().take(3).cloned().collect::<Vec<_>>().join(", "))]));
            }
        }
        if let Some(c) = f.ctx {
            ev.push(g(&format!("ctx_{}", c), &[("name", &f.name)]));
        }
        if let Some((exe, prod, comp)) = &f.exe {
            let info: Vec<&str> = [prod, comp].iter().filter_map(|x| x.as_deref()).collect();
            ev.push(g("exe_inside", &[("exe", exe), ("info", &info.join(" / "))]));
            if head.is_none() {
                if let Some(p) = prod {
                    head = Some(match comp {
                        Some(c) if !p.to_lowercase().contains(&c.to_lowercase()) => g("h_exe_comp", &[("prod", p), ("comp", c)]),
                        _ => g("h_exe", &[("prod", p)]),
                    });
                }
            }
        }
        if !f.groups.is_empty() {
            let parts: Vec<String> = f.groups.iter().map(|(gid, p)| g("group_pct", &[("group", &l.s("ext_groups", gid)), ("pct", &p.to_string())])).collect();
            let types: Vec<String> = f.types.iter().map(|(e, s)| format!("{} {}", if e.is_empty() { l.s("guess", "no_ext") } else { e.clone() }, l.size(*s))).collect();
            ev.push(g("content", &[("parts", &parts.join("; ")), ("types", &types.join(", "))]));
        }
        if !f.biggest.is_empty() {
            let files: Vec<String> = f.biggest.iter().map(|(n, s)| format!("{} ({})", n, l.size(*s))).collect();
            ev.push(g("biggest", &[("files", &files.join(", "))]));
        }
        let hints: Vec<String> = f.hints.iter().map(|h| l.data["hints"][*h].as_str().unwrap_or(h).to_string()).collect();
        if !hints.is_empty() {
            ev.push(g("by_name", &[("hints", &hints.join(", "))]));
        }
        let head = head.unwrap_or_else(|| {
            if let Some(d) = &f.dominant {
                g("h_dominant", &[("name", &f.name), ("group", &l.s("ext_groups", d))])
            } else if let Some(h) = hints.last() {
                g("h_hint", &[("name", &f.name), ("hint", h)])
            } else {
                g("h_data", &[("name", &f.name)])
            }
        });
        (head, ev)
    }
}
