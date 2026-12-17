//! The knowledge base: loading, checking and matching folders against it.

use super::*;

// ───────────────────────────── knowledge base ─────────────────────────────

pub(crate) struct Entry {
    pub(crate) id: String,
    pub(crate) level: String,
    pub(crate) category: String,
    pub(crate) container: bool,
    pub(crate) only_unexplained: bool,
    pub(crate) require: Vec<String>,
    pub(crate) exclude: Vec<String>,
    pub(crate) exclude_contains: Vec<String>,
    pub(crate) raw: Value,
}

pub(crate) struct KnowledgeBase {
    pub(crate) base_lang: String,
    pub(crate) entries: Vec<Entry>,
    pub(crate) exact: HashMap<String, usize>,
    pub(crate) patterns: HashMap<usize, Vec<(String, String, usize)>>,
    pub(crate) anywhere: HashMap<String, Vec<(String, usize)>>,
    pub(crate) anywhere_wild: Vec<(String, String, usize)>,
    pub(crate) files: HashMap<String, usize>,
    pub(crate) file_dirs: HashSet<String>,
    /// "%DRIVE%/…" folders and files: the same path from the root of any drive ("$recycle.bin")
    pub(crate) drive_paths: HashMap<String, usize>,
    pub(crate) drive_files: HashMap<String, usize>,
}

/// The variable for "the root of any drive", not only the system one (%SYSTEMDRIVE%).
pub(crate) const DRIVE_VAR: &str = "%drive%";

/// "$Recycle.Bin" from "%DRIVE%/$Recycle.Bin" (normalized), None for other paths.
fn drive_relative(raw: &str) -> Option<String> {
    let lower = raw.to_lowercase();
    let rest = lower.strip_prefix(DRIVE_VAR)?;
    let rest = rest.strip_prefix('/').or_else(|| rest.strip_prefix('\\'))?;
    let n = norm(rest).trim_matches('\\').to_string();
    (!n.is_empty() && !n.contains('%')).then_some(n)
}

/// true for "c:\\" and the like.
pub(crate) fn is_drive_root(npath: &str) -> bool {
    let b = npath.as_bytes();
    b.len() == 3 && b[1] == b':' && b[2] == b'\\'
}

/// The part of a path after its drive root ("$recycle.bin" of "d:\\$recycle.bin").
fn after_drive_root(npath: &str) -> Option<&str> {
    let b = npath.as_bytes();
    (b.len() > 3 && b[1] == b':' && b[2] == b'\\').then(|| &npath[3..])
}

pub(crate) type Profile = HashMap<String, String>;

pub(crate) fn build_profiles() -> Vec<Profile> {
    let env: HashMap<String, String> = std::env::vars().map(|(k, v)| (k.to_uppercase(), v)).collect();
    let sysd = env.get("SYSTEMDRIVE").cloned().unwrap_or_else(|| "C:".into());
    let mut base = Profile::new();
    base.insert("SYSTEMDRIVE".into(), sysd.clone());
    for k in ["WINDIR", "SYSTEMROOT", "PROGRAMDATA", "ALLUSERSPROFILE", "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432", "PUBLIC", "COMMONPROGRAMFILES"] {
        if let Some(v) = env.get(k) {
            base.insert(k.into(), real_path(v));
        }
    }
    let mut cur = base.clone();
    for k in ["USERPROFILE", "LOCALAPPDATA", "APPDATA", "TEMP", "TMP"] {
        if let Some(v) = env.get(k) {
            cur.insert(k.into(), real_path(v));
        }
    }
    // Documents, Videos… may live elsewhere (OneDrive moves them): %DOCUMENTS% and so on
    for (var, _, path) in known_folders() {
        cur.insert(var.into(), real_path(&path));
    }
    let cur_home = norm(cur.get("USERPROFILE").map(|s| s.as_str()).unwrap_or(""));
    let mut profiles = vec![cur];
    if let Ok(rd) = fs::read_dir(format!("{}\\Users", sysd)) {
        for e in rd.map_while(Result::ok) {
            let ft = match e.file_type() { Ok(f) => f, Err(_) => continue };
            if !ft.is_dir() || ft.is_symlink() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            let p = e.path().to_string_lossy().to_string();
            if ["public", "default", "default user", "all users", "defaultapppool"].contains(&name.as_str()) || norm(&p) == cur_home {
                continue;
            }
            let mut pr = base.clone();
            pr.insert("USERPROFILE".into(), p.clone());
            pr.insert("LOCALAPPDATA".into(), format!("{}\\AppData\\Local", p));
            pr.insert("APPDATA".into(), format!("{}\\AppData\\Roaming", p));
            pr.insert("TEMP".into(), format!("{}\\AppData\\Local\\Temp", p));
            pr.insert("TMP".into(), format!("{}\\AppData\\Local\\Temp", p));
            profiles.push(pr);
        }
    }
    profiles
}

/// "%USERPROFILE%/Documents/X" is also looked for in the real Documents folder when Windows keeps
/// it elsewhere (OneDrive): the same for Videos, Pictures, Music, Downloads and Desktop.
const MOVABLE: [(&str, &str); 6] = [("Documents", "DOCUMENTS"), ("Videos", "VIDEOS"), ("Pictures", "PICTURES"),
    ("Music", "MUSIC"), ("Downloads", "DOWNLOADS"), ("Desktop", "DESKTOP")];

pub(crate) fn expand_all(raw: &str, profiles: &[Profile]) -> Vec<String> {
    let mut out = expand_one(raw, profiles);
    let lower = raw.to_lowercase().replace('\\', "/");
    for (name, var) in MOVABLE {
        let prefix = format!("%userprofile%/{}", name.to_lowercase());
        if lower == prefix || lower.starts_with(&format!("{}/", prefix)) {
            let alt = format!("%{}%{}", var, &raw[prefix.len()..]);
            for s in expand_one(&alt, profiles) {
                if !out.iter().any(|o| same_path(o, &s)) {
                    out.push(s);
                }
            }
        }
    }
    out
}

fn same_path(a: &str, b: &str) -> bool {
    a.replace('/', "\\").to_lowercase() == b.replace('/', "\\").to_lowercase()
}

fn expand_one(raw: &str, profiles: &[Profile]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    'prof: for vars in profiles {
        let mut s = String::new();
        let mut rest = raw;
        while let Some(i) = rest.find('%') {
            s.push_str(&rest[..i]);
            let after = &rest[i + 1..];
            match after.find('%') {
                Some(j) => {
                    match vars.get(&after[..j].to_uppercase()) {
                        Some(v) => s.push_str(v),
                        None => continue 'prof,
                    }
                    rest = &after[j + 1..];
                }
                None => {
                    s.push_str(&rest[i..]);
                    rest = "";
                }
            }
        }
        s.push_str(rest);
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

pub(crate) fn str_list(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect(),
        _ => vec![],
    }
}

pub(crate) const KB_KEYS: &[&str] = &["id", "title", "category", "level", "what", "how", "paths", "files", "anywhere", "require",
    "exclude", "exclude_contains", "container", "only_unexplained"];
pub(crate) const TRANSLATED: [&str; 3] = ["title", "what", "how"];

pub(crate) fn is_translation_key(k: &str) -> bool {
    TRANSLATED.iter().any(|f| {
        k.strip_prefix(f).and_then(|r| r.strip_prefix('_')).map(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_lowercase())).unwrap_or(false)
    })
}

/// Checks one entry: id, level, known fields only, required texts, lists of strings, something to match.
pub(crate) fn validate_entry(e: &Value, seen: &HashSet<String>) -> Result<(), String> {
    let obj = e.as_object().ok_or("entry is not an object")?;
    let id = match e["id"].as_str() {
        Some(s) if !s.is_empty() => s,
        _ => return Err(format!("entry without id: {}", e["title"].as_str().unwrap_or("None"))),
    };
    if seen.contains(id) {
        return Err(format!("duplicate id: {}", id));
    }
    if !e["level"].as_str().map(|l| LEVELS.contains(&l)).unwrap_or(false) {
        return Err(format!("{}: level must be one of ('safe', 'caution', 'danger')", id));
    }
    let mut bad: Vec<&String> = obj.keys().filter(|k| !KB_KEYS.contains(&k.as_str()) && !is_translation_key(k) && !k.starts_with('_')).collect();
    if !bad.is_empty() {
        bad.sort();
        return Err(format!("{}: unknown fields {:?}", id, bad));
    }
    for k in ["title", "category", "what"] {
        if !e[k].as_str().map(|s| !s.trim().is_empty()).unwrap_or(false) {
            return Err(format!("{}: field '{}' is empty", id, k));
        }
    }
    for k in ["paths", "files", "anywhere", "exclude", "exclude_contains"] {
        if let Some(v) = obj.get(k) {
            let ok = v.as_array().map(|a| a.iter().all(|x| x.as_str().map(|s| !s.is_empty()).unwrap_or(false))).unwrap_or(false);
            if !ok {
                return Err(format!("{}: field '{}' must be a list of strings", id, k));
            }
        }
    }
    let has = |k: &str| obj.get(k).and_then(|v| v.as_array()).map(|a| !a.is_empty()).unwrap_or(false);
    if !(has("paths") || has("files") || has("anywhere")) {
        return Err(format!("{}: needs at least one of paths / files / anywhere", id));
    }
    Ok(())
}

impl KnowledgeBase {
    pub(crate) fn missing_translations(&self, lang: &str) -> Vec<String> {
        if lang == self.base_lang {
            return vec![];
        }
        let truthy = |v: &Value| v.as_str().map(|s| !s.is_empty()).unwrap_or(false);
        self.entries
            .iter()
            .filter(|e| TRANSLATED.iter().any(|f| truthy(&e.raw[*f]) && !truthy(&e.raw[format!("{}_{}", f, lang)])))
            .map(|e| e.id.clone())
            .collect()
    }

    pub(crate) fn load(text: &str, profiles: &[Profile]) -> Result<KnowledgeBase, String> {
        let data: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let mut kb = KnowledgeBase {
            base_lang: data["base_lang"].as_str().unwrap_or("ru").to_string(),
            entries: vec![],
            exact: HashMap::new(),
            patterns: HashMap::new(),
            anywhere: HashMap::new(),
            anywhere_wild: vec![],
            files: HashMap::new(),
            file_dirs: HashSet::new(),
            drive_paths: HashMap::new(),
            drive_files: HashMap::new(),
        };
        let mut seen = HashSet::new();
        for e in data["entries"].as_array().ok_or("'entries' must be a list")? {
            validate_entry(e, &seen)?;
            let id = e["id"].as_str().unwrap().to_string();
            seen.insert(id.clone());
            let level = e["level"].as_str().unwrap().to_string();
            let idx = kb.entries.len();
            for raw in str_list(&e["paths"]) {
                if let Some(rel) = drive_relative(&raw) {
                    kb.drive_paths.entry(rel).or_insert(idx);
                    continue;
                }
                for p in expand_all(&raw, profiles) {
                    let np = norm(&p);
                    if np.contains('*') || np.contains('?') {
                        let cut = np.find(['*', '?']).unwrap();
                        kb.patterns.entry(ncomp(&np)).or_default().push((np[..cut].to_string(), np.clone(), idx));
                    } else {
                        kb.exact.entry(np).or_insert(idx);
                    }
                }
            }
            for raw in str_list(&e["files"]) {
                if let Some(rel) = drive_relative(&raw) {
                    kb.drive_files.entry(rel).or_insert(idx);
                    continue;
                }
                for p in expand_all(&raw, profiles) {
                    let np = norm(&p);
                    if let Some(d) = parent_of(&np) {
                        let d = if d.len() == 2 { format!("{}\\", d) } else { d.to_string() };
                        kb.file_dirs.insert(d);
                    }
                    kb.files.entry(np).or_insert(idx);
                }
            }
            for raw in str_list(&e["anywhere"]) {
                let s = norm(&raw).trim_matches('\\').to_string();
                let (head, last) = match s.rfind('\\') {
                    Some(i) => (s[..i].to_string(), s[i + 1..].to_string()),
                    None => (String::new(), s.clone()),
                };
                if last.contains('*') || last.contains('?') {
                    kb.anywhere_wild.push((last, if head.is_empty() { head } else { format!("\\{}", head) }, idx));
                } else {
                    kb.anywhere.entry(last).or_default().push((format!("\\{}", s), idx));
                }
            }
            let exclude = str_list(&e["exclude"]).iter().flat_map(|r| expand_all(r, profiles)).map(|p| norm(&p)).collect();
            kb.entries.push(Entry {
                id,
                level,
                category: e["category"].as_str().unwrap_or("programs").to_string(),
                container: e["container"].as_bool().unwrap_or(false),
                only_unexplained: e["only_unexplained"].as_bool().unwrap_or(false),
                require: str_list(&e["require"]),
                exclude,
                exclude_contains: str_list(&e["exclude_contains"]).iter().map(|s| s.to_lowercase()).collect(),
                raw: e.clone(),
            });
        }
        Ok(kb)
    }

    pub(crate) fn text(&self, e: &Entry, field: &str, lang: &str) -> String {
        for code in [lang, FALLBACK_LANG] {
            if code == self.base_lang {
                break;
            }
            if let Some(v) = e.raw[format!("{}_{}", field, code)].as_str() {
                if !v.is_empty() {
                    return v.to_string();
                }
            }
        }
        e.raw[field].as_str().unwrap_or("").to_string()
    }

    pub(crate) fn anywhere_ok(&self, idx: usize, npath: &str, scan_path: &Path, active: &dyn Fn(usize) -> bool, explained: bool) -> bool {
        let e = &self.entries[idx];
        if active(idx) {
            return false;
        }
        if explained && e.only_unexplained {
            return false;
        }
        if e.exclude.iter().any(|x| is_under(npath, x)) || e.exclude_contains.iter().any(|s| npath.contains(s.as_str())) {
            return false;
        }
        if !e.require.is_empty() && !e.require.iter().any(|r| scan_path.join(r).exists()) {
            return false;
        }
        true
    }

    pub(crate) fn match_dir(&self, npath: &str, lname: &str, scan_path: &Path, active: &dyn Fn(usize) -> bool, explained: bool) -> Option<usize> {
        if let Some(&i) = self.exact.get(npath) {
            return Some(i);
        }
        if let Some(&i) = after_drive_root(npath).and_then(|rel| self.drive_paths.get(rel)) {
            return Some(i);
        }
        if let Some(pats) = self.patterns.get(&ncomp(npath)) {
            for (prefix, pat, i) in pats {
                if npath.starts_with(prefix.as_str()) && wild_match(pat, npath) {
                    return Some(*i);
                }
            }
        }
        if let Some(c) = self.anywhere.get(lname) {
            for (suffix, i) in c {
                if npath.ends_with(suffix.as_str()) && self.anywhere_ok(*i, npath, scan_path, active, explained) {
                    return Some(*i);
                }
            }
        }
        for (pat, head, i) in &self.anywhere_wild {
            if wild_match(pat, lname) {
                let before = &npath[..npath.len().saturating_sub(lname.len() + 1)];
                if (head.is_empty() || before.ends_with(head.as_str())) && self.anywhere_ok(*i, npath, scan_path, active, explained) {
                    return Some(*i);
                }
            }
        }
        None
    }
}
