//! Tests: cargo test

use super::*;

fn langs() -> Vec<Lang> {
    let mut v: Vec<Lang> = EMBEDDED_LANGS.iter().map(|t| serde_json::from_str::<Value>(t).unwrap()).map(|d| Lang { code: d["code"].as_str().unwrap().into(), data: d }).collect();
    v.sort_by(|a, b| a.code.cmp(&b.code));
    v
}

/// One built-in language by its code.
fn lang(code: &str) -> Lang {
    langs().into_iter().find(|l| l.code == code).expect("built-in language")
}

fn kb() -> KnowledgeBase {
    KnowledgeBase::load(EMBEDDED_KB, &build_profiles()).unwrap()
}

fn write(path: &Path, size: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![0u8; size]).unwrap();
}

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> TempDir {
        let p = std::env::temp_dir().join(format!("diskexplain_test_{}_{}_{}", tag, std::process::id(), random_token()));
        fs::create_dir_all(&p).unwrap();
        TempDir(PathBuf::from(real_path(&p.to_string_lossy())))
    }
    fn s(&self) -> String {
        self.0.to_string_lossy().to_string()
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// An artificial folder with typical clutter plus one unknown folder.
fn scan_fixture() -> (TempDir, Value, u64) {
    let t = TempDir::new("scan");
    let p = |s: &str| t.0.join(s);
    write(&p("proj/node_modules/lib/a.js"), 3 * MB as usize);
    write(&p("proj/node_modules/lib/node_modules/dep/b.js"), MB as usize); // nested
    write(&p("proj/src/main.js"), 1000);
    write(&p("proj/.venv/pyvenv.cfg"), 10);
    write(&p("proj/.venv/Lib/x.py"), 2 * MB as usize);
    write(&p("notvenv/.venv/x.py"), 2 * MB as usize); // no pyvenv.cfg
    write(&p("SomeApp/Cache/Cache_Data/data_1"), 2 * MB as usize); // Electron cache
    write(&p("Big/stuff.bin"), 6 * MB as usize); // "unknown"
    let kb = kb();
    let profiles = build_profiles();
    let mut sc = Scanner::new(&kb, 5 * MB, None);
    assert!(sc.run(&t.s(), 1));
    let total = sc.total;
    let report = build_report(&sc, &kb, &t.s(), &profiles, 0.1, &langs(), "en");
    (t, report, total)
}

fn group<'a>(r: &'a Value, id: &str) -> Option<&'a Value> {
    r["groups"].as_array().unwrap().iter().find(|g| g["id"].as_str() == Some(id) || g["key"].as_str() == Some(id))
}

#[test]
fn scan_results() {
    let (_t, r, total) = scan_fixture();
    // total size
    assert!((16 * MB..17 * MB).contains(&total), "total {}", total);
    // node_modules is counted once: the nested one is not a separate row
    let nm = group(&r, "node_modules").expect("node_modules");
    assert_eq!(nm["members"].as_array().unwrap().len(), 1);
    assert_eq!(nm["size"].as_u64().unwrap(), 4 * MB);
    // .venv needs pyvenv.cfg
    let venv = group(&r, "venv").expect("venv");
    let paths: Vec<&str> = venv["members"].as_array().unwrap().iter().map(|m| m["path"].as_str().unwrap()).collect();
    assert_eq!(paths.len(), 1);
    assert!(paths[0].contains("proj"));
    // generic Electron cache
    assert!(group(&r, "generic_chromium_cache").is_some());
    // texts in every language
    for field in ["title", "what", "how"] {
        let m = nm[field].as_object().unwrap();
        assert_eq!(m.len(), 2);
        assert_ne!(m["ru"], m["en"]);
    }
    // the only unknown folder is "Big", with a guess and evidence in every language
    let unknown: Vec<&Value> = r["groups"].as_array().unwrap().iter().filter(|g| g["level"] == "unknown").collect();
    let names: Vec<String> = unknown.iter().map(|g| base_name(g["members"][0]["path"].as_str().unwrap())).collect();
    assert_eq!(names, vec!["Big".to_string()]);
    for code in ["ru", "en"] {
        assert!(!unknown[0]["guess"][code].as_str().unwrap().is_empty());
        assert!(!unknown[0]["evidence"][code].as_array().unwrap().is_empty());
    }
    // totals never exceed what was scanned
    let sum: u64 = r["totals"].as_object().unwrap().values().map(|v| v.as_u64().unwrap()).sum();
    assert!(sum <= total);
}

/// A bigger tree with everything the scanner treats specially, scanned with 1 and with many
/// threads: the result must be the same item for item, in the same order.
#[test]
fn threads_give_the_same_result() {
    let t = TempDir::new("threads");
    let p = |s: &str| t.0.join(s);
    for k in 0..6 {
        write(&p(&format!("p{}/node_modules/l{}/a.js", k, k)), (k + 1) * 300_000);
        write(&p(&format!("p{}/node_modules/l{}/node_modules/d/b.js", k, k)), 700_000);
        write(&p(&format!("p{}/.venv/pyvenv.cfg", k)), 10);
        write(&p(&format!("p{}/.venv/Lib/x{}.py", k, k)), 1_200_000);
        write(&p(&format!("p{}/src/m.js", k)), 1000 * k);
        for j in 0..5 {
            write(&p(&format!("Big{}/sub{}/f{}.bin", k, j, j)), 600_000 + j * 1000);
        }
        write(&p(&format!("App{}/Cache/Cache_Data/data_1", k)), 1_500_000);
    }
    write(&p("notvenv/.venv/x.py"), 2 * MB as usize);
    fs::create_dir_all(p("empty/a/b/c")).unwrap();
    let kb = kb();
    let scan = |threads: usize| {
        let mut sc = Scanner::new(&kb, 2 * MB, None);
        assert!(sc.run(&t.s(), threads));
        (sc.items, sc.inaccessible, sc.n_inacc, sc.n_dirs, sc.n_files, sc.cloud, sc.total, sc.hardlinks)
    };
    let one = scan(1);
    assert!(one.0.iter().any(|i| i.kind == "unknown"));
    assert!(one.0.iter().any(|i| i.kind == "kb"));
    for threads in [2, 4, 8, 16] {
        for _ in 0..3 {
            assert_eq!(scan(threads), one, "{} threads", threads);
        }
    }
}

#[test]
fn threads_flag_and_disk_type() {
    let a = parse_args(&["--threads".into(), "4".into()]).unwrap();
    assert_eq!(a.threads, Some(4));
    assert!(parse_args(&["--threads".into(), "x".into()]).is_err());
    let sysd = format!("{}\\", std::env::var("SYSTEMDRIVE").unwrap_or_else(|_| "C:".into()));
    let n = default_threads(&sysd);
    assert!((1..=8).contains(&n));
    assert_eq!(has_seek_penalty("\\\\server\\share"), None);
}

#[test]
fn zero_threshold_lists_no_empty_folders() {
    let t = TempDir::new("empty");
    fs::create_dir_all(t.0.join("a").join("b")).unwrap();
    write(&t.0.join("small").join("f.bin"), 1000);
    let kb = kb();
    let mut sc = Scanner::new(&kb, 0, None);
    assert!(sc.run(&t.s(), 1));
    assert!(sc.items.iter().all(|it| it.kind != "unknown"));
}

#[test]
fn html_report() {
    let (_t, r, _) = scan_fixture();
    let page = render_html(&r, "tok123");
    assert!(!page.contains("__DATA__"));
    assert!(page.contains("const TOKEN = \"tok123\""));
    let json_text = page.split("id=\"data\">").nth(1).unwrap().split("</script>").next().unwrap();
    let data: Value = serde_json::from_str(json_text).unwrap();
    assert_eq!(data["langs"].as_object().unwrap().len(), 2);
    assert_eq!(data["lang"], "en");
    // a file name cannot break out of the data block
    let evil = "C:\\x\\</script><script>alert(1)</script><!--<script>";
    let page = render_html(&json!({"root": evil}), "");
    let block = page.split("id=\"data\">").nth(1).unwrap().split("</script>").next().unwrap();
    assert!(!block.contains('<'));
    let back: Value = serde_json::from_str(block).unwrap();
    assert_eq!(back["root"], evil);
}

#[test]
fn templates_fill_once() {
    assert_eq!(tpl("{name} by {pub}", &[("name", "App {pub}"), ("pub", "Acme")]), "App {pub} by Acme");
    assert_eq!(tpl("{a} {b} {", &[("a", "1")]), "1 {b} {");
    assert_eq!(tpl("{}{x}", &[("x", "y")]), "{}y");
}

#[test]
fn listing_errors_do_not_hang() {
    // a folder that cannot be listed is reported as inaccessible and the scan goes on
    let kb = kb();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let csc = format!("{}\\CSC", windir); // offline files cache: closed to normal users
    if !Path::new(&csc).exists() || fs::read_dir(&csc).is_ok() {
        return; // nothing to test on this machine
    }
    let t = TempDir::new("noaccess");
    let mut sc = Scanner::new(&kb, MB, None);
    assert!(sc.run(&t.s(), 1));
    let mut sc = Scanner::new(&kb, MB, None);
    assert!(!sc.run(&csc, 1)); // the root itself cannot be opened
}

#[test]
fn guess_from_registry_and_exe() {
    let t = TempDir::new("guess");
    let app = t.0.join("Acme Tool");
    write(&app.join("data.bin"), 1000);
    let progs = vec![(norm(&app.to_string_lossy()), "Acme Tool 3".to_string(), "Acme Corp".to_string())];
    let g = Guesser::with_programs(&build_profiles(), progs, "C:\\");
    let f = g.collect(&app.to_string_lossy());
    assert_eq!(f.exact.len(), 1);
    for l in langs() {
        let (head, ev) = Guesser::describe(&f, &l);
        assert!(head.contains("Acme Tool 3"), "{}", head);
        assert!(ev.iter().any(|e| e.contains("Acme Corp")));
    }
    // a folder inside the program folder is "part of" it
    let sub = app.join("plugins");
    fs::create_dir_all(&sub).unwrap();
    assert_eq!(g.collect(&sub.to_string_lossy()).owner.len(), 1);
    // .exe version info: any Windows exe has ProductName and CompanyName
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let info = exe_version_info(&format!("{}\\explorer.exe", windir));
    assert!(info.get("CompanyName").map(|c| c.contains("Microsoft")).unwrap_or(false), "{:?}", info);
    // the registry is readable and gives at least a few programs on any Windows
    assert!(!read_installed_programs().is_empty());
}

#[test]
fn compressed_size() {
    let t = TempDir::new("size");
    let f = t.0.join("a.bin");
    write(&f, 100_000);
    let a = allocated_size(&f.to_string_lossy()).unwrap();
    assert!((100_000..200_000).contains(&a));
    assert!(allocated_size(&t.0.join("missing").to_string_lossy()).is_none());
}

#[test]
fn languages() {
    let ls = langs();
    // English and Russian are built in; more languages may be added (see CONTRIBUTING.md)
    let codes: Vec<&str> = ls.iter().map(|l| l.code.as_str()).collect();
    assert!(codes.contains(&"en") && codes.contains(&"ru"), "{:?}", codes);
    let en = &lang("en");
    let ph = |s: &str| -> Vec<String> {
        let mut v: Vec<String> = s.split('{').skip(1).filter_map(|x| x.split_once('}').map(|y| y.0.to_string())).collect();
        v.sort();
        v
    };
    for l in &ls {
        for (section, value) in en.data.as_object().unwrap() {
            let Some(obj) = value.as_object() else { continue };
            let other = l.data[section].as_object().unwrap();
            assert_eq!(obj.keys().collect::<Vec<_>>(), other.keys().collect::<Vec<_>>(), "{}: {}", l.code, section);
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    assert_eq!(ph(s), ph(other[k].as_str().unwrap()), "{}: {}.{}", l.code, section, k);
                }
            }
        }
    }
    assert_eq!(lang("ru").size(GB * 3 / 2), "1,5 ГБ");
    assert_eq!(en.size(150 * GB), "150 GB");
    assert_eq!(en.size(5 * MB), "5 MB");
    assert_eq!(choose_language("auto", &ls, "ru"), "ru");
    assert_eq!(choose_language("en", &ls, "ru"), "en");
    assert_eq!(choose_language("xx", &ls, "ru"), "ru");
    assert_eq!(choose_language("auto", &ls, "de"), "en");
    assert_eq!(choose_language("RU", &ls, "en"), "ru");
    // --check-kb works in both languages
    for l in &ls {
        assert_eq!(check_kb(Ok(EMBEDDED_KB.to_string()), "kb", &ls, l), 0);
    }
}

#[test]
fn knowledge_base() {
    let kb = kb();
    assert!(kb.entries.len() > 300);
    assert!(kb.missing_translations("en").is_empty());
    let base = json!({"id": "x", "title": "X", "category": "dev", "level": "safe", "what": "w", "how": "h", "anywhere": ["x"]});
    let load = |entries: Value| KnowledgeBase::load(&json!({"entries": entries}).to_string(), &build_profiles());
    assert!(load(json!([base])).is_ok());
    let mut tr = base.clone();
    tr["title_de"] = json!("X");
    assert!(load(json!([tr])).is_ok());
    let bads = [("level", json!("maybe")), ("typo", json!(1)), ("anywhere", json!("x")), ("what", json!(""))];
    for (k, v) in bads {
        let mut b = base.clone();
        b[k] = v;
        assert!(load(json!([b])).is_err(), "{}", k);
    }
    let mut no_where = base.clone();
    no_where.as_object_mut().unwrap().remove("anywhere");
    assert!(load(json!([no_where])).is_err());
    assert!(load(json!([base, base])).is_err()); // duplicate id
}

#[test]
fn server_rules() {
    let map = vec![("C:\\Windows".to_string(), false)];
    let mut h: HashMap<String, String> = HashMap::new();
    h.insert("host".into(), "127.0.0.1:5000".into());
    let req = |line: &str, h: &HashMap<String, String>| handle_request(line, h, 5000, "secret", b"page", &map, false).0;
    assert_eq!(req("GET / HTTP/1.1", &h), 200);
    assert_eq!(req("GET /open?oid=1 HTTP/1.1", &h), 403); // no token
    h.insert("x-token".into(), "secret".into());
    assert_eq!(req("GET /open?oid=1 HTTP/1.1", &h), 200);
    assert_eq!(req("GET /open?oid=2 HTTP/1.1", &h), 404); // not in the report
    assert_eq!(req("GET /open?oid=0 HTTP/1.1", &h), 404);
    assert_eq!(req("GET /open?oid=abc HTTP/1.1", &h), 400);
    assert_eq!(req("POST /open?oid=1 HTTP/1.1", &h), 501);
    h.insert("host".into(), "evil.example:5000".into()); // DNS rebinding
    assert_eq!(req("GET / HTTP/1.1", &h), 403);
}

#[test]
fn helpers() {
    assert!(is_under("c:\\a\\b", "c:\\a"));
    assert!(is_under("c:\\a", "c:\\a"));
    assert!(!is_under("c:\\ab", "c:\\a"));
    assert_eq!(norm("C:\\Program Files\\App\\"), "c:\\program files\\app");
    assert_eq!(norm("C:/x//y/./z/../w"), "c:\\x\\y\\w");
    assert_eq!(norm("C:\\"), "c:\\");
    assert_eq!(to_ext("C:\\a"), "\\\\?\\C:\\a");
    assert_eq!(to_ext("\\\\srv\\share"), "\\\\?\\UNC\\srv\\share");
    assert_eq!(normalize_root("C:"), "C:\\");
    assert_eq!(normalize_root("C:\""), "C:\\");
    assert_eq!(normalize_root("C:/Windows/"), "C:\\Windows");
    assert!(wild_match("* previews.lrdata", "my previews.lrdata"));
    assert!(!wild_match("world_of_tanks*", "tanks"));
    let a = parse_args(&["D:\\".into(), "--json=x.json".into(), "--no-server".into(), "--unknown-min-gb".into(), "0.5".into()]).unwrap();
    assert_eq!((a.root.as_str(), a.json.as_deref(), a.no_server, a.min_gb), ("D:\\", Some("x.json"), true, 0.5));
    assert!(parse_args(&["--nope".into()]).is_err());
    // "." and ".." are resolved to a full path
    let cwd = std::env::current_dir().unwrap().to_string_lossy().to_string();
    assert_eq!(normalize_root("."), cwd);
    assert_eq!(normalize_root("C:\\Windows\\System32\\.."), "C:\\Windows");
    assert_eq!(norm("\\\\Srv\\Share\\\\x"), "\\\\srv\\share\\x");
    assert_eq!(norm("Ж:\\a\\\\b"), "ж:\\a\\b");
}

#[test]
fn argument_errors_are_translated() {
    let ls = langs();
    let e = parse_args(&["--threads".into()]).unwrap_err();
    assert_eq!(e, ArgError::NeedsValue("--threads".into()));
    assert_eq!(parse_args(&["--bogus".into()]).unwrap_err(), ArgError::Unknown("--bogus".into()));
    assert_eq!(parse_args(&["--threads".into(), "x".into()]).unwrap_err(), ArgError::NotANumber("--threads".into(), "x".into()));
    assert_eq!(parse_args(&["--unknown-min-gb".into(), "0,5".into()]).unwrap().min_gb, 0.5);
    assert_eq!(parse_args(&["--threads".into(), "--lang".into(), "en".into()]).unwrap_err(), ArgError::NeedsValue("--threads".into()));
    for l in &ls {
        for err in [e.text(l), ArgError::Unknown("--bogus".into()).text(l)] {
            assert!(!err.contains('{'), "{}", err); // every placeholder filled
        }
        for key in ["usage", "arguments", "options", "help"] {
            assert_ne!(l.s("help", key), key);
        }
    }
    assert_ne!(lang("en").s("cli", "arg_unknown"), lang("ru").s("cli", "arg_unknown"));
    // an older lang file without a key falls back to English, not to the bare key
    let old = Lang { code: "xx".into(), data: json!({"cli": {}}) };
    assert_eq!(old.s("cli", "press_enter"), lang("en").s("cli", "press_enter"));
}

#[test]
fn hints_come_from_the_folders_own_name() {
    let profiles = build_profiles();
    let local = profiles[0]["LOCALAPPDATA"].clone();
    let home = profiles[0]["USERPROFILE"].clone();
    // whole drive scanned: the user name and AppData\Local are not hints, the folder name is
    let g = Guesser::with_programs(&profiles, vec![], "C:\\");
    let np = norm(&format!("{}\\Steam Stuff\\x", local));
    assert_eq!(&np[g.own_start(&np)..], "steam stuff\\x");
    let np = norm(&format!("{}\\Games-backup", home));
    assert_eq!(&np[g.own_start(&np)..], "games-backup");
    let np = norm("C:\\Games\\Big");
    assert_eq!(&np[g.own_start(&np)..], "games\\big");
    // a folder inside Temp\claude was scanned: "temp" and "claude" above it are not hints,
    // and the folder is named by itself, not "Temp"
    let t = TempDir::new("hints");
    let big = t.0.join("Big");
    write(&big.join("data.bin"), 1000);
    let g = Guesser::with_programs(&profiles, vec![], &t.s());
    let f = g.collect(&big.to_string_lossy());
    assert!(f.hints.is_empty(), "{:?}", f.hints);
    assert_eq!(f.name, "Big");
    // the same folder seen from the whole drive still says where it lives
    let g = Guesser::with_programs(&profiles, vec![], "C:\\");
    let f = g.collect(&big.to_string_lossy());
    assert!(f.hints.contains(&"temp"), "{:?}", f.hints);
}

#[test]
fn common_files_is_not_a_program() {
    let profiles = build_profiles();
    let g = Guesser::with_programs(&profiles, vec![], "C:\\");
    for pf in ["PROGRAMFILES", "PROGRAMFILES(X86)"] {
        let p = format!("{}\\Common Files\\Avid\\Audio", profiles[0][pf]);
        assert_eq!(g.context(&p), (Some("pf"), "Avid".to_string()), "{}", p);
    }
}

#[test]
fn audio_and_mod_manager_entries_match() {
    let kb = kb();
    let profiles = build_profiles();
    let id = |p: String| {
        let np = norm(&p);
        let lname = np.rsplit('\\').next().unwrap().to_string();
        kb.match_dir(&np, &lname, Path::new(&p), &|_| false, false).map(|i| kb.entries[i].id.clone())
    };
    let (pf, x86, pd, local) = (&profiles[0]["PROGRAMFILES"], &profiles[0]["PROGRAMFILES(X86)"], &profiles[0]["PROGRAMDATA"], &profiles[0]["LOCALAPPDATA"]);
    assert_eq!(id(format!("{}\\Waves", x86)).as_deref(), Some("waves"));
    assert_eq!(id(format!("{}\\Waves Audio", pd)).as_deref(), Some("waves"));
    assert_eq!(id(format!("{}\\Common Files\\Avid", pf)).as_deref(), Some("audio_plugins"));
    assert_eq!(id(format!("{}\\Plugin Alliance", pf)).as_deref(), Some("audio_plugins"));
    assert_eq!(id(format!("{}\\NexusMods.App", local)).as_deref(), Some("nexusmods_app"));
}

#[test]
fn history_offers_a_week_and_a_month_ago() {
    let t = TempDir::new("baselines");
    let dir = t.0.join("history");
    let snap = |local: &str| snapshot(&json!({"root": "C:\\", "version": "2.1.0", "groups": []}), local);
    for s in ["2026-11-01_100000", "2026-11-20_100000", "2026-11-30_100000", "2026-12-01_100000", "2026-12-02_090000"] {
        save(&dir, "C:\\", &snap(s), s).unwrap();
    }
    let b = load_baselines(&dir, "C:\\", "2026-12-02_120000");
    let got: Vec<(&str, &str)> = b.iter().map(|(id, v)| (*id, v["local"].as_str().unwrap())).collect();
    assert_eq!(got, [("last", "2026-12-02_090000"), ("week", "2026-11-20_100000"), ("month", "2026-11-01_100000")]);
    // the version of the earlier scan reaches the page
    let c = compare(&json!({"groups": []}), &b[0].1, true);
    assert_eq!(c["previous"]["version"], "2.1.0");
    // only recent scans: no "week" or "month"
    let t2 = TempDir::new("baselines2");
    let dir2 = t2.0.join("history");
    for s in ["2026-12-01_100000", "2026-12-02_090000"] {
        save(&dir2, "C:\\", &snap(s), s).unwrap();
    }
    assert_eq!(load_baselines(&dir2, "C:\\", "2026-12-02_120000").len(), 1);
}

#[test]
fn history_compares_with_the_previous_scan() {
    let t = TempDir::new("history");
    let dir = t.0.join("history");
    let report = |chrome: u64, extra: Option<u64>, used: u64| {
        let mut groups = vec![json!({"key": "kb:chrome_cache", "kind": "kb", "level": "safe", "title": {"en": "Chrome cache"}, "size": chrome})];
        if let Some(s) = extra {
            groups.push(json!({"key": "kb:old_thing", "kind": "kb", "level": "caution", "title": {"en": "Old thing"}, "size": s}));
        }
        json!({"root": "C:\\", "created": "2026-12-01T10:00:00Z", "scanned": used, "disk": {"total": 1000 * GB, "used": used, "free": 1},
               "totals": {"safe": chrome, "caution": 0, "danger": 0, "unknown": 0}, "groups": groups})
    };
    // nothing saved yet: no comparison
    assert!(load_previous(&dir, "C:\\").is_none());
    let first = report(2 * GB, Some(500 * MB), 600 * GB);
    save(&dir, "C:\\", &snapshot(&first, "2026-12-01 13:00"), "2026-12-01_130000").unwrap();
    // another folder's history is not mixed in
    save(&dir, "D:\\Games", &snapshot(&json!({"root": "D:\\Games", "groups": []}), "x"), "2026-12-01_130001").unwrap();
    // second scan: Chrome cache grew, "old thing" is gone, a new group appeared
    let mut second = report(5 * GB, None, 603 * GB);
    second["groups"].as_array_mut().unwrap().push(json!({"key": "unknown:C:\\New", "kind": "unknown", "level": "unknown", "title": "New", "size": GB}));
    let prev = load_previous(&dir, "c:\\").expect("found by the same root, any case");
    assert_eq!(prev["local"], "2026-12-01 13:00");
    attach(&mut second, &prev, true);
    let g = &second["groups"];
    assert_eq!(g[0]["prev"], json!(2 * GB));
    assert!(g[1]["prev"].is_null()); // new
    assert_eq!(second["gone"][0]["key"], "kb:old_thing");
    assert_eq!(second["gone"][0]["size"], json!(500 * MB));
    assert_eq!(used_delta(&second), Some(3 * GB as i64));
    let ru = &lang("ru");
    assert_eq!(ru.size_delta(3 * GB as i64), "+3,0 ГБ");
    assert_eq!(ru.size_delta(-(300 * MB as i64)), "−300 МБ");
    // only the last KEEP summaries of a folder are kept
    for i in 0..KEEP + 5 {
        save(&dir, "C:\\", &snapshot(&second, "y"), &format!("2026-12-02_{:06}", i)).unwrap();
    }
    // (plus one per older day: here 2026-12-01)
    let c_files = fs::read_dir(&dir).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with("c_")).count();
    assert_eq!(c_files, KEEP + 1);
    assert_eq!(load_previous(&dir, "C:\\").unwrap()["local"], "y");
    assert!(load_previous(&dir, "D:\\Games").is_some());
    // the page shows it: the data carries "previous", "prev" and "gone"
    let page = render_html(&second, "");
    assert!(page.contains("\"previous\"") && page.contains("\"gone\""));
}

#[test]
fn new_knowledge_base_entries_match() {
    let kb = kb();
    let id = |p: &str, explained: bool| {
        let np = norm(p);
        let lname = np.rsplit('\\').next().unwrap().to_string();
        kb.match_dir(&np, &lname, Path::new(p), &|_| false, explained).map(|i| kb.entries[i].id.clone())
    };
    assert_eq!(id("D:\\Games\\War Thunder", false).as_deref(), Some("war_thunder"));
    assert_eq!(id("D:\\SteamLibrary\\steamapps\\common\\Path of Exile", true).as_deref(), Some("path_of_exile"));
    assert_eq!(id("D:\\Games\\STALCRAFT", false).as_deref(), Some("stalcraft"));
    // WebView2 data of an unknown app is explained, inside a known app it is not split out
    assert_eq!(id("C:\\Users\\x\\AppData\\Local\\SomeApp\\EBWebView", false).as_deref(), Some("webview2_data"));
    assert_eq!(id("C:\\Users\\x\\AppData\\Local\\SomeApp\\EBWebView", true), None);
    assert_eq!(ext_group(".tib"), "backups");
    // a game Steam is downloading right now is not offered for deletion
    let dl = id("D:\\SteamLibrary\\steamapps\\downloading", true).expect("steam_downloading");
    assert_eq!(kb.entries.iter().find(|e| e.id == dl).unwrap().level, "caution");
}

#[test]
fn history_unknown_folders_need_the_same_threshold() {
    let t = TempDir::new("history_unknown");
    let still_here = t.0.join("StillHere");
    fs::create_dir_all(&still_here).unwrap();
    let key_here = format!("unknown:{}", still_here.to_string_lossy());
    let key_gone = format!("unknown:{}", t.0.join("Deleted").to_string_lossy());
    let report = |min: u64, groups: Value| json!({"root": "C:\\", "scanned": 1, "unknown_min": min, "groups": groups});
    let prev_groups = json!([
        {"key": key_here, "level": "unknown", "title": "StillHere", "size": 3 * GB},
        {"key": key_gone, "level": "unknown", "title": "Deleted", "size": 2 * GB},
        {"key": "unknown:C:\\Other", "level": "unknown", "title": "Other", "size": GB}]);
    let prev = snapshot(&report(GB, prev_groups), "x");
    // same threshold: a folder that fell below it is not "gone", a deleted one is
    let mut now = report(GB, json!([{"key": "unknown:C:\\Other", "level": "unknown", "size": GB}]));
    attach(&mut now, &prev, true);
    let gone: Vec<&str> = now["gone"].as_array().unwrap().iter().map(|g| g["key"].as_str().unwrap()).collect();
    assert_eq!(gone, vec![key_gone.as_str()]);
    assert_eq!(now["groups"][0]["prev"], json!(GB));
    // another threshold: unknown folders are not compared at all
    let mut now = report(GB / 50, json!([{"key": "unknown:C:\\Other", "level": "unknown", "size": GB},
                                         {"key": "kb:x", "level": "safe", "size": GB}]));
    attach(&mut now, &prev, true);
    assert!(now["gone"].as_array().unwrap().is_empty());
    assert!(now["groups"][0].get("prev").is_none());
    assert!(now["groups"][1]["prev"].is_null()); // a knowledge base group is still compared: new
}

#[test]
fn lang_option_without_value_is_not_a_language() {
    // "--lang --no-open": the language falls back, and parsing reports the missing value
    assert_eq!(parse_args(&["--lang".into(), "--no-open".into()]).unwrap_err(), ArgError::NeedsValue("--lang".into()));
}

/// A Telegram client installed in its own folder (AyuGram in "C:\for workers\aye" and the like):
/// its cache and session are recognized there too, not only in %APPDATA%.
#[test]
fn telegram_client_in_its_own_folder() {
    let t = TempDir::new("telegram");
    let p = |s: &str| t.0.join(s);
    write(&p("for workers/aye/AyuGram.exe"), 1_500_000);
    write(&p("for workers/aye/tdata/key_datas"), 100);
    write(&p("for workers/aye/tdata/D877F783D5D3EF8C/maps"), 2_000_000);
    write(&p("for workers/aye/tdata/user_data/cache/0/AB12"), 3_000_000);
    write(&p("for workers/aye/tdata/user_data/media_cache/1/CD34"), 2_000_000);
    write(&p("for workers/aye/tdata/user_data#2/cache/0/EF56"), 1_500_000);
    // a folder that is only named like it is left alone
    write(&p("work/tdata/user_data/report.docx"), 1_500_000);
    let kb = kb();
    let mut sc = Scanner::new(&kb, MB, None);
    assert!(sc.run(&t.s(), 1));
    let found = |id: &str| -> Vec<String> {
        sc.items.iter().filter(|i| i.entry.map(|e| kb.entries[e].id == id).unwrap_or(false)).map(|i| base_name(&i.path)).collect()
    };
    let mut cache = found("telegram_cache");
    cache.sort();
    assert_eq!(cache, vec!["user_data".to_string(), "user_data#2".to_string()]);
    assert_eq!(found("telegram_data"), vec!["tdata".to_string()]);
    // the cache is no longer part of the unknown space of "for workers"
    let unknown = sc.items.iter().find(|i| i.kind == "unknown" && base_name(&i.path) == "for workers").map(|i| i.size).unwrap_or(0);
    assert!(unknown < 2 * MB, "unknown {}", unknown);
}

#[test]
fn context_menu_command_and_report_extras() {
    assert_eq!(menu_command("C:\\Tools\\DiskExplain.exe"), "\"C:\\Tools\\DiskExplain.exe\" \"%V\"");
    // a dragged or right-clicked drive arrives as C:" (Windows turns \" into a quote)
    assert_eq!(normalize_root("C:\""), "C:\\");
    let (_t, r, _) = scan_fixture();
    assert!(r["anon"].as_array().unwrap().iter().any(|p| p[1] == "%USERPROFILE%"));
    assert_eq!(r["repo"], "https://github.com/not-frontee/DiskExplain");
    assert!(parse_args(&["--no-guess".into()]).is_err()); // removed
    let a = parse_args(&["--install-menu".into()]).unwrap();
    assert!(a.install_menu && !a.uninstall_menu);
}

#[test]
fn vs_code_entries_match() {
    let kb = kb();
    let profiles = build_profiles();
    let appdata = profiles[0]["APPDATA"].clone();
    let id = |p: String| {
        let np = norm(&p);
        let lname = np.rsplit('\\').next().unwrap().to_string();
        kb.match_dir(&np, &lname, Path::new(&p), &|_| false, false).map(|i| kb.entries[i].id.clone())
    };
    assert_eq!(id(format!("{}\\Code\\User\\workspaceStorage", appdata)).as_deref(), Some("vscode_workspace"));
    assert_eq!(id(format!("{}\\Code\\logs", appdata)).as_deref(), Some("vscode_logs"));
    assert_eq!(id(format!("{}\\Code - Insiders\\Cache", appdata)).as_deref(), Some("vscode_insiders_cache"));
}

#[test]
fn several_drives() {
    let drives = vec!["C:\\".to_string(), "D:\\".to_string(), "E:\\".to_string()];
    assert_eq!(pick_drives("\n", &drives).unwrap(), drives);
    assert_eq!(pick_drives("d", &drives).unwrap(), ["D:\\"]);
    assert_eq!(pick_drives("C:, E:", &drives).unwrap(), ["C:\\", "E:\\"]);
    assert_eq!(pick_drives("св", &drives).unwrap(), ["C:\\", "D:\\"]); // Russian layout: с = C, в = D
    assert_eq!(pick_drives("cc", &drives).unwrap(), ["C:\\"]);
    assert_eq!(pick_drives("x", &drives), Err("x".to_string()));
    assert!(parse_args(&["--all".into()]).unwrap().all);
    // one page: languages once, ids unique across drives
    let r = |root: &str| json!({"root": root, "version": "x", "langs": {"en": {}}, "lang": "en",
        "groups": [{"key": "kb:a", "members": [{"oid": 1, "path": root}]}]});
    let (a, mut b) = (r("C:\\"), r("D:\\"));
    shift_oids(&mut b, 5);
    assert_eq!(b["groups"][0]["members"][0]["oid"], 6);
    let all = combine(vec![a, b]);
    assert_eq!(all["drives"].as_array().unwrap().len(), 2);
    assert!(all["drives"][0]["langs"].is_null() && !all["langs"].is_null());
    assert_eq!(all["version"], "x");
    assert!(render_html(&all, "").contains("\"drives\""));
}

#[test]
fn progress_line_fits_the_window() {
    let t = "  folders: 1  files: 2  → \u{1}";
    let line = progress_line(t, "C:\\Users\\you\\AppData\\Local\\Google\\Chrome\\User Data", 40);
    assert_eq!(line.chars().count(), 40);
    assert!(line.contains("…") && line.trim_end().ends_with("User Data"), "{}", line);
    let short = progress_line(t, "C:\\Games", 60);
    assert_eq!(short.chars().count(), 60);
    assert!(short.contains("→ C:\\Games"));
    assert_eq!(progress_line(t, "C:\\x", 10).chars().count(), 10); // narrower than the text itself
}

#[test]
fn documents_moved_to_onedrive() {
    let mut p = Profile::new();
    p.insert("USERPROFILE".into(), "C:\\Users\\A".into());
    p.insert("DOCUMENTS".into(), "C:\\Users\\A\\OneDrive\\Документы".into());
    let got = expand_all("%USERPROFILE%/Documents/Electronic Arts/The Sims 4", &[p.clone()]);
    assert_eq!(got.len(), 2, "{:?}", got);
    assert!(got[0].starts_with("C:\\Users\\A/Documents") || got[0].starts_with("C:\\Users\\A\\Documents"), "{:?}", got);
    assert!(got[1].contains("OneDrive"), "{:?}", got);
    // not moved: only one path
    p.insert("DOCUMENTS".into(), "C:\\Users\\A\\Documents".into());
    let got = expand_all("%USERPROFILE%/Documents/Rockstar Games", &[p.clone()]);
    assert_eq!(got.len(), 1, "{:?}", got);
    // other users have no known folders: their own Documents only
    let mut other = Profile::new();
    other.insert("USERPROFILE".into(), "C:\\Users\\B".into());
    assert_eq!(expand_all("%USERPROFILE%/Videos/x", &[other]).len(), 1);
    // a folder that only starts like Documents is not touched
    assert_eq!(expand_all("%USERPROFILE%/DocumentsOld", &[p]).len(), 1);
}

#[test]
fn node_modules_inside_apps_is_not_offered() {
    let kb = kb();
    let profiles = build_profiles();
    let id = |p: String| {
        let np = norm(&p);
        let lname = np.rsplit('\\').next().unwrap().to_string();
        kb.match_dir(&np, &lname, Path::new(&p), &|_| false, false).map(|i| kb.entries[i].id.clone())
    };
    let (local, home) = (&profiles[0]["LOCALAPPDATA"], &profiles[0]["USERPROFILE"]);
    // a part of Discord itself and a plugin of another tool: not project dependencies
    assert_ne!(id(format!("{}\\Discord\\app-1.0.9273\\modules\\discord_voice-1\\discord_voice\\node_modules", local)).as_deref(), Some("node_modules"));
    assert_ne!(id(format!("{}\\.codex\\plugins\\cache\\browser\\node_modules", home)).as_deref(), Some("node_modules"));
    // a project on the desktop still is
    assert_eq!(id(format!("{}\\Desktop\\my-app\\node_modules", home)).as_deref(), Some("node_modules"));
}

/// A file with several hard links (WinSxS and the folders it shares files with) is counted once,
/// at the first place it is met in directory order, whatever the number of threads.
#[test]
fn hard_links_are_counted_once() {
    let t = TempDir::new("hardlinks");
    if !has_file_ids(&t.s()) {
        return; // the temp folder is not on NTFS / ReFS: no file ids to tell links apart
    }
    write(&t.0.join("a").join("big.bin"), 3 * MB as usize);
    fs::create_dir_all(t.0.join("b")).unwrap();
    fs::hard_link(t.0.join("a").join("big.bin"), t.0.join("b").join("big.bin")).unwrap();
    fs::hard_link(t.0.join("a").join("big.bin"), t.0.join("b").join("again.bin")).unwrap();
    write(&t.0.join("c").join("other.bin"), MB as usize);
    let kb = kb();
    for threads in [1, 4] {
        let mut sc = Scanner::new(&kb, MB, None);
        assert!(sc.run(&t.s(), threads));
        assert!((4 * MB..4 * MB + 64 * 1024).contains(&sc.total), "{} threads: total {}", threads, sc.total);
        assert_eq!(sc.hardlinks, 6 * MB);
        assert_eq!(sc.n_files, 4); // still listed as files
        // "a" comes first and keeps the size, "b" holds only links met again
        let unknown = |name: &str| sc.items.iter().find(|i| i.kind == "unknown" && base_name(&i.path) == name).map(|i| i.size);
        assert_eq!(unknown("a"), Some(3 * MB));
        assert_eq!(unknown("b"), None);
    }
}

/// Sizes are what files take on disk: a compressed file counts with its compressed size.
#[test]
fn compressed_files_count_their_size_on_disk() {
    assert_eq!(counted_size(1000, 4096, 0, String::new), (4096, 0));
    assert_eq!(counted_size(5000, 8192, FA_OFFLINE, String::new), (0, 5000));
    let t = TempDir::new("compressed");
    let f = t.0.join("zeros.bin");
    write(&f, 4 * MB as usize);
    // the listing gives sizes and ids without opening files
    let Listing::Entries(ents, true) = list_dir(&t.s()) else { panic!("cannot list {}", t.s()) };
    let e = ents.iter().find(|e| e.name == "zeros.bin").expect("listed");
    assert_eq!(e.len, 4 * MB);
    assert!(e.alloc >= 4 * MB);
    assert!(!e.is_dir() && !e.is_link());
    let compressed = std::process::Command::new("compact").args(["/c", "/q"]).arg(&f)
        .stdout(std::process::Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
    let attrs = fs::metadata(&f).map(|m| m.file_attributes()).unwrap_or(0);
    if !compressed || attrs & FA_COMPRESSED == 0 {
        return; // the temp folder's file system cannot compress
    }
    let kb = kb();
    let mut sc = Scanner::new(&kb, MB, None);
    assert!(sc.run(&t.s(), 1));
    assert!(sc.total < MB, "a compressed file of zeros counted as {}", sc.total);
}

/// The Recycle Bin, restore points and the page file are recognized in the root of any drive,
/// not only on the system one.
#[test]
fn drive_root_entries_on_every_drive() {
    let kb = kb();
    let id = |p: &str| {
        let np = norm(p);
        let lname = np.rsplit('\\').next().unwrap().to_string();
        kb.match_dir(&np, &lname, Path::new(p), &|_| false, false).map(|i| kb.entries[i].id.clone())
    };
    let file = |dir: &str, name: &str| kb_file(&kb, dir, name).map(|i| kb.entries[i].id.clone());
    for d in ["C", "D", "E"] {
        assert_eq!(id(&format!("{}:\\$Recycle.Bin", d)).as_deref(), Some("recycle_bin"));
        assert_eq!(id(&format!("{}:\\System Volume Information", d)).as_deref(), Some("svi"));
        assert_eq!(file(&format!("{}:\\", d.to_lowercase()), "pagefile.sys").as_deref(), Some("pagefile"));
    }
    // only in the root
    assert_ne!(id("D:\\Backup\\$Recycle.Bin").as_deref(), Some("recycle_bin"));
    assert_eq!(file("d:\\backup", "pagefile.sys"), None);
    // the system drive keeps its own entries
    let sysd = std::env::var("SYSTEMDRIVE").unwrap_or_else(|_| "C:".into());
    assert_eq!(file(&norm(&format!("{}\\", sysd)), "hiberfil.sys").as_deref(), Some("hiberfil"));
}

#[test]
fn doubtful_entries_are_not_safe() {
    let kb = kb();
    for id in ["fortnite_demos", "cs2_replays", "dota2_replays", "game_replays", "spotify_cache", "electron_updater_cache", "oem_drivers"] {
        let e = kb.entries.iter().find(|e| e.id == id).expect(id);
        assert_eq!(e.level, "caution", "{}", id);
    }
}

#[test]
fn two_saved_reports_are_compared() {
    let report = |root: &str, created: &str, groups: Value, used: u64| json!({"root": root, "created": created, "version": VERSION,
        "scanned": used, "disk": {"total": 1000 * GB, "used": used, "free": 1}, "unknown_min": GB,
        "totals": {"safe": 0, "caution": 0, "danger": 0, "unknown": 0}, "groups": groups, "langs": {"en": {}}, "lang": "en"});
    let old = report("C:\\", "2026-12-01T10:00:00Z", json!([
        {"key": "kb:chrome_cache", "level": "safe", "title": {"en": "Chrome cache", "ru": "Кэш Chrome"}, "size": 2 * GB},
        {"key": "kb:old_thing", "level": "caution", "title": {"en": "Old thing"}, "size": GB}]), 600 * GB);
    let new = report("C:\\", "2026-12-10T10:00:00Z", json!([
        {"key": "kb:chrome_cache", "level": "safe", "title": {"en": "Chrome cache", "ru": "Кэш Chrome"}, "size": 5 * GB},
        {"key": "kb:new_thing", "level": "caution", "title": {"en": "New thing"}, "size": GB}]), 604 * GB);
    // both a saved page and a --json file can be read
    let from_page = report_from_text(&render_html(&old, "")).unwrap();
    assert_eq!(from_page, old);
    assert_eq!(report_from_text(&serde_json::to_string_pretty(&new).unwrap()).unwrap(), new);
    assert!(report_from_text("<html>nothing here</html>").is_err());
    assert!(report_from_text("{\"a\": 1}").is_err());

    let (r, roots) = compare_values(&from_page, new.clone());
    assert_eq!(roots, ["C:\\"]);
    assert_eq!(r["compared"], true);
    assert_eq!(r["groups"][0]["prev"], json!(2 * GB));
    assert!(r["groups"][1]["prev"].is_null());
    assert_eq!(r["gone"][0]["key"], "kb:old_thing");
    assert_eq!(used_delta(&r), Some(4 * GB as i64));
    let rows = changes(&r, &lang("ru"));
    assert_eq!(rows.iter().map(|x| x.0).collect::<Vec<_>>(), [3 * GB as i64, GB as i64, -(GB as i64)]);
    assert_eq!(rows[0].1, "Кэш Chrome");
    assert!(render_html(&r, "").contains("\"compared\":true"));

    // another drive: nothing to compare
    let other = report("D:\\", "2026-12-10T10:00:00Z", json!([]), GB);
    assert!(compare_values(&old, other).1.is_empty());
    // a page of several drives: each drive with its own
    let both = combine(vec![new.clone(), report("D:\\", "2026-12-10T10:00:00Z", json!([]), GB)]);
    let (r, roots) = compare_values(&old, both);
    assert_eq!(roots, ["C:\\"]);
    assert_eq!(r["drives"][0]["groups"][0]["prev"], json!(2 * GB));
    assert!(r["drives"][1]["compared"].is_null());

    let a = parse_args(&["--compare".into(), "old.html".into(), "new.html".into()]).unwrap();
    assert_eq!(a.compare, Some(("old.html".to_string(), "new.html".to_string())));
    let a = parse_args(&["--compare=old.json".into(), "new.json".into(), "--no-open".into()]).unwrap();
    assert_eq!(a.compare, Some(("old.json".to_string(), "new.json".to_string())));
    assert!(a.no_open);
    assert_eq!(parse_args(&["--compare".into(), "old.html".into()]).unwrap_err(), ArgError::NeedsValue("--compare".into()));
}

/// Files with hard links in other folders too (a package store and the projects made from it)
/// are not "can be freed" in the safe folder where they are counted: deleting it alone frees nothing.
#[test]
fn hard_linked_files_in_safe_folders_are_not_counted_as_freeable() {
    let t = TempDir::new("shared");
    if !has_file_ids(&t.s()) {
        return; // no file ids on the temp folder's file system: no hard links to tell apart
    }
    // ".mypy_cache" (safe) comes first in directory order and keeps the size
    write(&t.0.join(".mypy_cache").join("store.bin"), 3 * MB as usize);
    write(&t.0.join(".mypy_cache").join("own.bin"), 2 * MB as usize);
    fs::create_dir_all(t.0.join("proj")).unwrap();
    fs::hard_link(t.0.join(".mypy_cache").join("store.bin"), t.0.join("proj").join("store.bin")).unwrap();
    let kb = kb();
    let mut sc = Scanner::new(&kb, MB, None);
    assert!(sc.run(&t.s(), 2));
    let cache = sc.items.iter().find(|i| i.kind == "kb" && base_name(&i.path) == ".mypy_cache").expect("cache item");
    assert_eq!(cache.shared, 3 * MB);
    let r = build_report(&sc, &kb, &t.s(), &build_profiles(), 0.1, &langs(), "en");
    let g = group(&r, "python_tool_caches").expect("group");
    assert!(g["size"].as_u64().unwrap() >= 5 * MB);
    assert_eq!(g["shared"], json!(3 * MB));
    // only the cache's own file can be freed
    let safe = r["totals"]["safe"].as_u64().unwrap();
    assert!((2 * MB..3 * MB).contains(&safe), "safe {}", safe);
    assert_eq!(r["shared"], json!(3 * MB));
    assert!(render_html(&r, "").contains("\"shared\""));
}

/// Reports made before 2.4.0 measured sizes another way, and the comparison says so; 2.4.0 itself
/// already measured on disk.
#[test]
fn comparison_with_reports_before_on_disk_sizes() {
    assert_eq!(sizes_of(&json!({"version": "2.3.4"})), Value::Null);
    assert_eq!(sizes_of(&json!({})), Value::Null);
    assert_eq!(sizes_of(&json!({"version": "2.4.0"})), json!(SIZES));
    assert_eq!(sizes_of(&json!({"version": "10.0.1"})), json!(SIZES));
    let report = |version: Value, sizes: Value| json!({"root": "C:\\", "version": version, "sizes": sizes, "scanned": GB, "groups": []});
    let now = report(json!(VERSION), json!(SIZES));
    for (prev, differ) in [(report(json!("2.3.4"), Value::Null), true), (report(json!("2.4.0"), Value::Null), false), (now.clone(), false)] {
        let mut r = now.clone();
        attach(&mut r, &snapshot(&prev, "x"), true);
        assert_eq!(sizes_differ(&r), differ, "{}", prev["version"]);
    }
    for l in langs() {
        for (sec, k) in [("cli", "compare_sizes"), ("report", "since_sizes"), ("report", "note_shared"), ("report", "hero_shared")] {
            assert!(!l.s(sec, k).is_empty(), "{} {}", l.code, k);
        }
    }
}

/// Two saved reports: an unknown folder missing from the newer one may only have fallen below
/// the threshold, and the disk now says nothing about it.
#[test]
fn compared_reports_do_not_look_at_the_disk() {
    let t = TempDir::new("compare_maybe");
    let here = t.0.join("StillOnDisk");
    fs::create_dir_all(&here).unwrap();
    let key = format!("unknown:{}", here.to_string_lossy());
    let report = |created: &str, groups: Value| json!({"root": "C:\\", "created": created, "version": VERSION, "sizes": SIZES,
        "scanned": GB, "unknown_min": GB, "totals": {"safe": 0, "caution": 0, "danger": 0, "unknown": 0}, "groups": groups});
    let old = report("2026-12-01T10:00:00Z", json!([{"key": key, "level": "unknown", "title": "StillOnDisk", "size": 2 * GB}]));
    let new = report("2026-12-10T10:00:00Z", json!([]));
    let (r, _) = compare_values(&old, new.clone());
    assert_eq!(r["gone"][0]["key"], json!(key));
    assert_eq!(r["gone"][0]["maybe"], json!(true));
    let rows = changes(&r, &lang("en"));
    assert!(rows[0].2.contains("under"), "{}", rows[0].2);
    // a scan made just now: the folder is still there, so it only fell below the threshold
    let mut live = new;
    attach(&mut live, &snapshot(&old, "x"), true);
    assert!(live["gone"].as_array().unwrap().is_empty());
}

#[test]
fn levels_agree_and_steam_anywhere() {
    let kb = kb();
    let level = |id: &str| kb.entries.iter().find(|e| e.id == id).unwrap_or_else(|| panic!("{}", id)).level.clone();
    for id in ["oem_downloads", "usoprivate", "package_cache", "oem_drivers"] {
        assert_eq!(level(id), "caution", "{}", id);
    }
    let id = |p: &str| {
        let np = norm(p);
        let lname = np.rsplit('\\').next().unwrap().to_string();
        kb.match_dir(&np, &lname, Path::new(p), &|_| false, false).map(|i| kb.entries[i].id.clone())
    };
    let pd = std::env::var("PROGRAMDATA").unwrap_or_else(|_| "C:\\ProgramData".into());
    assert_eq!(id(&format!("{}\\Intel\\Package Cache", pd)).as_deref(), Some("package_cache"));
    assert_eq!(id(&format!("{}\\chocolatey\\.chocolatey", pd)), None); // part of Chocolatey itself
    assert_eq!(id(&format!("{}\\USOPrivate", pd)).as_deref(), Some("usoprivate"));
    // Steam installed elsewhere (D:\Steam): recognized by steam.exe next to its folders
    let t = TempDir::new("steam");
    let steam = t.0.join("Steam");
    write(&steam.join("steam.exe"), 10);
    for d in ["logs", "appcache\\httpcache", "depotcache", "userdata", "steamui"] {
        fs::create_dir_all(steam.join(d)).unwrap();
    }
    let s = |sub: &str| id(&format!("{}\\{}", steam.to_string_lossy(), sub));
    assert_eq!(id(&steam.to_string_lossy()).as_deref(), Some("steam_root"));
    assert_eq!(s("logs").as_deref(), Some("steam_junk"));
    assert_eq!(s("appcache\\httpcache").as_deref(), Some("steam_junk"));
    assert_eq!(s("depotcache").as_deref(), Some("steam_client_cache"));
    assert_eq!(s("userdata").as_deref(), Some("steam_userdata"));
    assert_eq!(s("steamui").as_deref(), Some("steam_client_files"));
    // a folder called Steam without the client is not taken for it
    let other = t.0.join("Other").join("Steam");
    fs::create_dir_all(other.join("logs")).unwrap();
    assert_eq!(id(&other.to_string_lossy()), None);
    assert_eq!(id(&other.join("logs").to_string_lossy()), None);
}
