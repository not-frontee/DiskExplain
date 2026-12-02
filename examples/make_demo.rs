//! Builds a demo report from fictional data (for the README screenshots).
//!
//! Run from the project root:  cargo run --release --example make_demo
//! Texts come from the real knowledge base, language files and report template in assets/;
//! paths, sizes and the "previous scan" are made up. Screenshots: open docs/demo_report.html?lang=en or ?lang=ru.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const GB: f64 = 1024.0 * 1024.0 * 1024.0;
const FALLBACK: &str = "en";

fn gb(v: f64) -> u64 {
    (v * GB) as u64
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {}", path.display(), e))
}

/// Entry text in a language: the translation, else English, else the base language.
fn text(e: &Value, field: &str, lang: &str, base: &str) -> String {
    for code in [lang, FALLBACK] {
        if code == base {
            break;
        }
        if let Some(v) = e[format!("{}_{}", field, code)].as_str().filter(|s| !s.is_empty()) {
            return v.to_string();
        }
    }
    e[field].as_str().unwrap_or("").to_string()
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let assets = root.join("assets");
    let kb: Value = serde_json::from_str(&read(&assets.join("knowledge_base.json"))).expect("knowledge base");
    let base = kb["base_lang"].as_str().unwrap_or("ru").to_string();
    let entries: BTreeMap<String, Value> =
        kb["entries"].as_array().expect("entries").iter().map(|e| (e["id"].as_str().unwrap().to_string(), e.clone())).collect();
    let mut langs: BTreeMap<String, Value> = BTreeMap::new();
    for f in fs::read_dir(assets.join("lang")).expect("assets/lang").flatten() {
        if f.path().extension().map(|x| x == "json").unwrap_or(false) {
            let d: Value = serde_json::from_str(&read(&f.path())).expect("language file");
            langs.insert(d["code"].as_str().unwrap().to_string(), d);
        }
    }
    let template = read(&assets.join("report_template.html"));
    let per_lang = |e: &Value, field: &str| -> Value {
        Value::Object(langs.keys().map(|c| (c.clone(), json!(text(e, field, c, &base)))).collect())
    };

    let u = r"C:\Users\User";
    let (l, r) = (format!(r"{}\AppData\Local", u), format!(r"{}\AppData\Roaming", u));
    type Member = (String, f64, Vec<(&'static str, f64)>);
    let m = |p: &str, size: f64, top: Vec<(&'static str, f64)>| -> Member { (p.to_string(), size, top) };
    // (entry id, members, size in GB at the previous scan or None = new)
    let demo: Vec<(&str, Vec<Member>, Option<f64>)> = vec![
        ("steam_common", vec![m(r"C:\Program Files (x86)\Steam\steamapps\common", 150.2,
            vec![("Cyberpunk 2077", 71.2), ("Baldurs Gate 3", 66.0), ("Counter-Strike 2", 34.1), ("Hades II", 9.6)])], Some(116.4)),
        ("videos", vec![m(&format!(r"{}\Videos", u), 22.4, vec![("Counter-Strike 2", 14.1), ("Captures", 6.2), ("Discord Clips", 2.1)])], Some(19.0)),
        ("windows_old", vec![m(r"C:\Windows.old", 24.6, vec![("Windows", 17.9), ("Program Files", 4.1), ("Users", 2.3)])], None),
        ("winsxs", vec![m(r"C:\Windows\WinSxS", 14.2, vec![])], Some(13.9)),
        ("hiberfil", vec![m(r"C:\hiberfil.sys", 12.7, vec![])], Some(12.7)),
        ("downloads", vec![m(&format!(r"{}\Downloads", u), 18.3, vec![("win11.iso", 6.1), ("Installers", 4.4)])], Some(11.2)),
        ("node_modules", vec![m(&format!(r"{}\Projects\site\node_modules", u), 1.4, vec![]),
            m(&format!(r"{}\Projects\bot\node_modules", u), 0.9, vec![]),
            m(&format!(r"{}\Projects\old-shop\node_modules", u), 2.6, vec![])], Some(4.8)),
        ("chrome_cache", vec![m(&format!(r"{}\Google\Chrome\User Data\Default\Cache", l), 2.9, vec![]),
            m(&format!(r"{}\Google\Chrome\User Data\Default\Service Worker\CacheStorage", l), 1.8, vec![])], Some(2.2)),
        ("telegram_cache", vec![m(&format!(r"{}\Telegram Desktop\tdata\user_data", r), 6.4, vec![])], Some(5.1)),
        ("nvidia_shader", vec![m(&format!(r"{}\NVIDIA\DXCache", l), 3.9, vec![])], Some(3.8)),
        ("softdist_download", vec![m(r"C:\Windows\SoftwareDistribution\Download", 4.6, vec![])], Some(1.2)),
        ("user_temp", vec![m(&format!(r"{}\Temp", l), 7.3, vec![])], Some(6.0)),
        ("recycle_bin", vec![m(r"C:\$Recycle.Bin", 34.2, vec![])], Some(30.9)),
        ("discord_cache", vec![m(&format!(r"{}\discord\Cache", r), 1.1, vec![])], Some(0.9)),
        ("docker_disk", vec![m(&format!(r"{}\Docker\wsl", l), 12.5, vec![("disk", 12.5)])], Some(12.1)),
        ("npm_cache", vec![m(&format!(r"{}\npm-cache", l), 1.7, vec![])], Some(1.6)),
        ("pagefile", vec![m(r"C:\pagefile.sys", 31.9, vec![])], Some(31.9)),
        ("system32", vec![m(r"C:\Windows\System32", 11.8, vec![("DriverStore", 6.2)])], Some(11.7)),
    ];
    // groups of the previous scan that are gone now: (entry id, size in GB)
    let gone_ids = [("nvidia_installers", 2.4)];
    // unknown folders: (path, GB, top, GB at the previous scan, guess and evidence per language)
    // — the texts the app writes for such folders (see src/guess.rs)
    type Unknown = (String, f64, Vec<(&'static str, f64)>, Option<f64>, Value);
    let unknown: Vec<Unknown> = vec![
        (r"C:\Games\SomeOnlineGame".to_string(), 23.5, vec![("client", 21.4), ("launcher", 1.6)], Some(23.1), json!({
            "en": ["Most likely “SomeOnlineGame Launcher” (Example Studio)", [
                "A folder in the drive root — people often install games and programs here or keep their own files.",
                "Contains a program: launcher.exe — SomeOnlineGame Launcher / Example Studio.",
                "Contents: game assets 91%; program files 6% (types: .pak 21.3 GB, .dll 1.2 GB).",
                "The name suggests: games."]],
            "ru": ["Скорее всего, «SomeOnlineGame Launcher» (Example Studio)", [
                "Папка в корне диска — сюда часто ставят игры и программы или складывают свои файлы.",
                "Внутри программа: launcher.exe — SomeOnlineGame Launcher / Example Studio.",
                "По содержимому: игровые ресурсы — 91%; программные файлы — 6% (типы: .pak 21,3 ГБ, .dll 1,2 ГБ).",
                "По названию похоже на: игры."]]})),
        (format!(r"{}\SomeEditor", r), 3.4, vec![("cache", 2.7)], None, json!({
            "en": ["Folder “SomeEditor”: mostly video", [
                "Settings and data of “SomeEditor” (AppData\\Roaming).",
                "Contents: video 78%; databases and logs 12% (types: .mp4 2.6 GB, .db 410 MB)."]],
            "ru": ["Папка «SomeEditor»: в основном видео", [
                "Настройки и данные программы «SomeEditor» (AppData\\Roaming).",
                "По содержимому: видео — 78%; базы данных и журналы — 12% (типы: .mp4 2,6 ГБ, .db 410 МБ)."]]})),
    ];

    let mut oid = 0;
    let mut member = |path: &str, size: f64, top: &[(&str, f64)]| -> Value {
        oid += 1;
        json!({"oid": oid, "path": path, "size": gb(size), "total": gb(size), "excl": gb(size), "nfiles": 1000,
               "top": top.iter().map(|(n, s)| json!([n, gb(*s)])).collect::<Vec<_>>(),
               "inaccessible": false, "is_file": path.ends_with(".sys")})
    };
    let mut groups: Vec<Value> = vec![];
    for (id, members, prev) in &demo {
        let e = &entries[*id];
        let mut ms: Vec<Value> = members.iter().map(|(p, s, t)| member(p, *s, t)).collect();
        ms.sort_by_key(|m| std::cmp::Reverse(m["size"].as_u64()));
        let size: u64 = ms.iter().map(|m| m["size"].as_u64().unwrap()).sum();
        groups.push(json!({"key": format!("kb:{}", id), "kind": "kb", "level": e["level"], "id": id, "category": e["category"],
            "title": per_lang(e, "title"), "what": per_lang(e, "what"), "how": per_lang(e, "how"),
            "members": ms, "size": size, "excl": size, "inaccessible": false, "prev": prev.map(gb)}));
    }
    for (path, size, top, prev, texts) in &unknown {
        let m = member(path, *size, top);
        let name = path.rsplit('\\').next().unwrap();
        let pick = |i: usize| -> Value { Value::Object(langs.keys().map(|c| (c.clone(), texts[c][i].clone())).collect()) };
        groups.push(json!({"key": format!("unknown:{}", path), "kind": "unknown", "level": "unknown", "category": "unknown",
            "title": name, "what": "", "how": "", "size": m["size"], "excl": m["size"], "members": [m],
            "inaccessible": false, "prev": prev.map(gb), "guess": pick(0), "evidence": pick(1)}));
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g["size"].as_u64()));

    let mut totals: Map<String, Value> = ["safe", "caution", "danger", "unknown"].iter().map(|k| (k.to_string(), json!(0u64))).collect();
    for g in &groups {
        let k = g["level"].as_str().unwrap();
        totals[k] = json!(totals[k].as_u64().unwrap() + g["excl"].as_u64().unwrap());
    }
    let gone: Vec<Value> = gone_ids.iter().map(|(id, s)| {
        let e = &entries[*id];
        json!({"key": format!("kb:{}", id), "title": per_lang(e, "title"), "level": e["level"], "size": gb(*s)})
    }).collect();

    let (total_disk, used, prev_used) = (gb(476.0), gb(441.0), gb(389.0));
    let classified: u64 = totals.values().map(|v| v.as_u64().unwrap()).sum();
    let mut prev_totals = totals.clone();
    prev_totals["safe"] = json!(totals["safe"].as_u64().unwrap() - gb(6.3));
    prev_totals["caution"] = json!(totals["caution"].as_u64().unwrap() - gb(39.8));
    let report_langs: Map<String, Value> = langs.iter().map(|(c, d)| {
        let keep = ["code", "name", "locale", "decimal", "units", "levels", "categories", "report"];
        (c.clone(), Value::Object(keep.iter().map(|k| (k.to_string(), d[*k].clone())).collect()))
    }).collect();
    let report = json!({
        "version": env!("CARGO_PKG_VERSION"), "root": "C:\\", "created": "2026-12-02T12:00", "duration": 9.8,
        "disk": {"total": total_disk, "used": used, "free": total_disk - used},
        "scanned": used - gb(9.0), "cloud": 0, "n_dirs": 184_312, "n_files": 912_448, "n_inacc": 41,
        "inaccessible": [r"C:\System Volume Information", r"C:\Program Files\WindowsApps", r"C:\Windows\CSC"],
        "is_admin": false, "totals": totals, "other": (used - gb(9.0)).saturating_sub(classified),
        "unaccounted": gb(9.0), "unknown_min": gb(1.0), "groups": groups,
        "lang": "en", "fallback": FALLBACK, "base": base, "langs": report_langs,
        "repo": env!("CARGO_PKG_REPOSITORY"),
        "anon": [[format!(r"{}\AppData\Local", u), "%LOCALAPPDATA%"], [format!(r"{}\AppData\Roaming", u), "%APPDATA%"], [u.to_string(), "%USERPROFILE%"], [r"C:\ProgramData".to_string(), "%PROGRAMDATA%".to_string()]],
        "previous": {"version": env!("CARGO_PKG_VERSION"), "created": "2026-11-18T12:00", "local": "2026-11-18 15:00", "scanned": prev_used - gb(9.0),
                     "disk": {"total": total_disk, "used": prev_used, "free": total_disk - prev_used}, "totals": prev_totals},
        "gone": gone,
    });
    // the same embedding as src/report.rs: every "<" escaped, so nothing in the data can end the <script> block
    let data = report.to_string().replace('<', "\\u003c");
    let page = template.replace("__TOKEN__", "").replace("__DATA__", &data);
    let out = root.join("docs").join("demo_report.html");
    fs::write(&out, page).expect("write docs/demo_report.html");
    println!("{}", out.display());
}
