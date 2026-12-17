//! DiskExplain — a Windows disk analyzer that explains what your folders are.
//!
//! One self-contained .exe: the knowledge base, the language files and the report template are
//! embedded at build time. A `knowledge_base.json` or a `lang` folder next to the exe overrides them.
//! The app NEVER deletes anything; it only reads sizes and explains.

use serde_json::{json, Map, Value};
use std::ffi::c_void;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;
const MIN_ITEM: u64 = MB;
const RETAIN_CHILD: u64 = MB;
const FALLBACK_LANG: &str = "en";

const FA_DIRECTORY: u32 = 0x10;
const FA_SPARSE: u32 = 0x200;
const FA_REPARSE_POINT: u32 = 0x400;
const FA_COMPRESSED: u32 = 0x800;
const FA_OFFLINE: u32 = 0x1000;
const FA_RECALL_ON_OPEN: u32 = 0x40000;
const FA_RECALL_ON_DATA_ACCESS: u32 = 0x400000;
const FA_CLOUD: u32 = FA_OFFLINE | FA_RECALL_ON_OPEN | FA_RECALL_ON_DATA_ACCESS;
const LEVELS: [&str; 3] = ["safe", "caution", "danger"];

const EMBEDDED_KB: &str = include_str!("../assets/knowledge_base.json");
const EMBEDDED_LANGS: &[&str] = &[include_str!("../assets/lang/en.json"), include_str!("../assets/lang/ru.json")];
const TEMPLATE: &str = include_str!("../assets/report_template.html");

mod winapi;
mod paths;
mod lang;
mod kb;
mod scan;
mod guess;
mod report;
mod server;
mod history;
mod compare;
#[cfg(test)]
mod tests;

use winapi::*;
use paths::*;
use lang::*;
use kb::*;
use scan::*;
use guess::*;
use report::*;
use server::*;
use history::*;
use compare::*;

// ───────────────────────────── --check-kb ─────────────────────────────

fn check_kb(kb_text: Result<String, String>, kb_name: &str, langs: &[Lang], l: &Lang) -> i32 {
    let kb = match kb_text.and_then(|t| KnowledgeBase::load(&t, &build_profiles())) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("{}", l.t("cli", "kb_error", &[("path", kb_name), ("err", &e)]));
            return 1;
        }
    };
    let mut errors = vec![];
    for e in &kb.entries {
        for lg in langs {
            if lg.data["categories"].get(&e.category).is_none() {
                errors.push(format!("{}: unknown category '{}' in lang/{}.json", e.id, e.category, lg.code));
            }
        }
    }
    if !errors.is_empty() {
        errors.truncate(5);
        eprintln!("{}", l.t("cli", "kb_error", &[("path", kb_name), ("err", &errors.join("; "))]));
        return 1;
    }
    let count = |lv: &str| kb.entries.iter().filter(|e| e.level == lv).count().to_string();
    println!("{}", l.t("cli", "kb_ok", &[("n", &kb.entries.len().to_string()), ("safe", &count("safe")), ("caution", &count("caution")), ("danger", &count("danger"))]));
    for lg in langs {
        if lg.code == kb.base_lang {
            continue;
        }
        let missing = kb.missing_translations(&lg.code);
        if missing.is_empty() {
            println!("{}", l.t("cli", "kb_complete", &[("lang", &lg.code)]));
        } else {
            let ids: Vec<&str> = missing.iter().take(8).map(|s| s.as_str()).collect();
            println!("{}", l.t("cli", "kb_missing", &[("lang", &lg.code), ("n", &missing.len().to_string()), ("ids", &ids.join(", "))]));
        }
    }
    0
}

// ───────────────────────────── help ─────────────────────────────

fn usage(l: &Lang) -> String {
    let u = l.s("help", "usage");
    let pad = " ".repeat(u.chars().count() + 18);
    format!("{}: DiskExplain.exe [root] [--lang LANG] [--kb KB] [--out OUT] [--json JSON] [--unknown-min-gb GB]\n{}[--compare OLD NEW] [--all] [--threads N] [--no-open] [--no-server] [--no-history] [--install-menu] [--uninstall-menu] [-q] [--check-kb] [--version] [-h]", u, pad)
}

fn print_help(l: &Lang) {
    let h = |k: &str| l.s("help", k);
    let (pos, opts) = (h("arguments"), h("options"));
    println!("{}\n", usage(l));
    println!("{}\n", h("description"));
    println!("{}:", pos);
    println!("  {:<20}  {}\n", "root", h("root"));
    println!("{}:", opts);
    let rows = [
        ("-h, --help", h("help")), ("--lang LANG", h("lang")), ("--kb KB", h("kb")), ("--out OUT", h("out")),
        ("--json JSON", h("json")), ("--compare OLD NEW", h("compare")), ("--unknown-min-gb GB", h("unknown_min_gb")), ("--all", h("all")), ("--threads N", h("threads")), ("--no-open", h("no_open")),
        ("--no-server", h("no_server")), ("--no-history", h("no_history")), ("--install-menu", h("install_menu")), ("--uninstall-menu", h("uninstall_menu")), ("-q, --quiet", h("quiet")),
        ("--check-kb", h("check_kb")), ("--version", h("version")),
    ];
    for (k, v) in rows {
        println!("  {:<20}  {}", k, v);
    }
}

// ───────────────────────────── main ─────────────────────────────

fn normalize_root(arg: &str) -> String {
    let mut a = arg.trim().trim_matches('"').trim().replace('/', "\\");
    if a.is_empty() {
        a = format!("{}\\", std::env::var("SYSTEMDRIVE").unwrap_or_else(|_| "C:".into()));
    }
    if a.len() == 2 && a.ends_with(':') {
        a.push('\\');
    }
    if a.ends_with("\\.") {
        a.truncate(a.len() - 1);
    }
    // relative paths, "." and ".." are resolved to a full path
    let p = std::path::absolute(&a).unwrap_or_else(|_| PathBuf::from(&a));
    let mut s = p.to_string_lossy().to_string();
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s
}

fn choose_language(requested: &str, langs: &[Lang], system: &str) -> String {
    let req = requested.to_lowercase();
    if req != "auto" && langs.iter().any(|l| l.code == req) {
        return req;
    }
    if langs.iter().any(|l| l.code == system) {
        return system.to_string();
    }
    if langs.iter().any(|l| l.code == FALLBACK_LANG) { FALLBACK_LANG.to_string() } else { langs[0].code.clone() }
}

#[derive(Debug)]
struct Args {
    root: String,
    lang: String,
    kb: Option<String>,
    out: Option<String>,
    json: Option<String>,
    /// --compare OLD NEW: two saved reports
    compare: Option<(String, String)>,
    min_gb: f64,
    threads: Option<usize>,
    all: bool,
    no_open: bool,
    no_server: bool,
    install_menu: bool,
    uninstall_menu: bool,
    no_history: bool,
    quiet: bool,
    check_kb: bool,
    help: bool,
    version: bool,
}

/// A command-line mistake; the message is translated where it is printed.
#[derive(Debug, PartialEq)]
enum ArgError {
    Unknown(String),
    NeedsValue(String),
    NotANumber(String, String),
}

impl ArgError {
    fn text(&self, l: &Lang) -> String {
        match self {
            ArgError::Unknown(a) => l.t("cli", "arg_unknown", &[("arg", a)]),
            ArgError::NeedsValue(o) => l.t("cli", "arg_value", &[("opt", o)]),
            ArgError::NotANumber(o, v) => l.t("cli", "arg_number", &[("opt", o), ("value", v)]),
        }
    }
}

fn parse_args(args: &[String]) -> Result<Args, ArgError> {
    let mut a = Args { root: String::new(), lang: "auto".into(), kb: None, out: None, json: None, compare: None, min_gb: 1.0, threads: None, all: false,
        no_open: false, no_server: false, install_menu: false, uninstall_menu: false, no_history: false, quiet: false, check_kb: false, help: false, version: false };
    let mut root_set = false;
    let mut i = 0;
    while i < args.len() {
        let s = args[i].as_str();
        // --opt=value is accepted too
        let (name, inline) = match s.split_once('=') {
            Some((n, v)) if s.starts_with("--") => (n, Some(v.to_string())),
            _ => (s, None),
        };
        let mut value = || -> Result<String, ArgError> {
            if let Some(v) = &inline {
                return Ok(v.clone());
            }
            i += 1;
            // the next option is not taken as this option's value
            match args.get(i) {
                Some(v) if !v.starts_with("--") => Ok(v.clone()),
                _ => Err(ArgError::NeedsValue(name.to_string())),
            }
        };
        match name {
            "--lang" => a.lang = value()?,
            "--kb" => a.kb = Some(value()?),
            "--out" => a.out = Some(value()?),
            "--json" => a.json = Some(value()?),
            "--compare" => {
                let old = value()?;
                // the second report is always the next argument (also after --compare=OLD)
                i += 1;
                match args.get(i) {
                    Some(v) if !v.starts_with("--") => a.compare = Some((old, v.clone())),
                    _ => return Err(ArgError::NeedsValue(name.to_string())),
                }
            }
            "--unknown-min-gb" => {
                let v = value()?;
                a.min_gb = v.trim().replace(',', ".").parse().map_err(|_| ArgError::NotANumber(name.to_string(), v.clone()))?;
            }
            "--threads" => {
                let v = value()?;
                let n: usize = v.trim().parse().map_err(|_| ArgError::NotANumber(name.to_string(), v.clone()))?;
                a.threads = Some(n.clamp(1, 64));
            }
            "--all" => a.all = true,
            "--no-open" => a.no_open = true,
            "--no-server" => a.no_server = true,
            "--install-menu" => a.install_menu = true,
            "--uninstall-menu" => a.uninstall_menu = true,
            "--no-history" => a.no_history = true,
            "-q" | "--quiet" => a.quiet = true,
            "--check-kb" => a.check_kb = true,
            "--version" => a.version = true,
            "-h" | "--help" | "/?" => a.help = true,
            _ if s.starts_with('-') && s.len() > 1 && !root_set => return Err(ArgError::Unknown(s.to_string())),
            _ if !root_set => {
                a.root = s.to_string();
                root_set = true;
            }
            _ => return Err(ArgError::Unknown(s.to_string())),
        }
        i += 1;
    }
    Ok(a)
}

/// The knowledge base text: --kb, else knowledge_base.json next to the exe, else the embedded one.
fn kb_source(kb_arg: &Option<String>, exe_dir: &Path) -> (Result<String, String>, String) {
    let path = kb_arg.clone().or_else(|| {
        let p = exe_dir.join("knowledge_base.json");
        if p.exists() { Some(p.to_string_lossy().to_string()) } else { None }
    });
    match path {
        Some(p) => (fs::read_to_string(&p).map_err(|e| e.to_string()), p),
        None => (Ok(EMBEDDED_KB.to_string()), "knowledge_base.json (embedded)".into()),
    }
}

fn run(argv: &[String]) -> i32 {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|x| x.to_path_buf())).unwrap_or_default();
    let langs = load_languages(&exe_dir);
    if langs.is_empty() {
        eprintln!("No language files found");
        return 2;
    }
    // the language is needed before full parsing, so errors and help are already translated
    let requested = argv.iter().position(|a| a == "--lang").and_then(|i| argv.get(i + 1).filter(|v| !v.starts_with("--")).cloned())
        .or_else(|| argv.iter().find_map(|a| a.strip_prefix("--lang=").map(|s| s.to_string())))
        .unwrap_or_else(|| "auto".into());
    let lang = choose_language(&requested, &langs, system_ui_language());
    let l = langs.iter().find(|x| x.code == lang).unwrap();
    let _ = PRESS_ENTER.set(l.s("cli", "press_enter"));
    if !["auto", lang.as_str()].contains(&requested.to_lowercase().as_str()) {
        let avail: Vec<&str> = langs.iter().map(|x| x.code.as_str()).collect();
        eprintln!("{}", l.t("cli", "lang_unknown", &[("req", &requested), ("lang", &lang), ("available", &avail.join(", "))]));
    }
    let args = match parse_args(argv) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{}\n\n{}", usage(l), l.t("cli", "arg_error", &[("err", &e.text(l))]));
            return 2;
        }
    };
    if args.help {
        print_help(l);
        return 0;
    }
    if args.version {
        println!("DiskExplain {}", VERSION);
        return 0;
    }
    if args.install_menu || args.uninstall_menu {
        return context_menu(args.install_menu, l);
    }
    if let Some((old, new)) = &args.compare {
        return compare_reports(old, new, &args, &exe_dir, l);
    }
    let (kb_text, kb_name) = kb_source(&args.kb, &exe_dir);
    if args.check_kb {
        return check_kb(kb_text, &kb_name, &langs, l);
    }

    let Some(roots) = choose_roots(&args, l) else { return 2 };
    let profiles = build_profiles();
    let kb = match kb_text.and_then(|t| KnowledgeBase::load(&t, &profiles)) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("{}", l.t("cli", "kb_error", &[("path", &kb_name), ("err", &e)]));
            return 2;
        }
    };

    println!("{}", l.s("cli", "never_deletes"));
    if !is_admin() {
        println!("{}", l.s("cli", "admin_hint"));
    }
    let stamp = local_stamp(); // one time for the report name and the history
    let mut reports: Vec<Value> = vec![];
    let mut open_map: Vec<(String, bool)> = vec![];
    for root in &roots {
        let ctx = ScanCtx { args: &args, kb: &kb, profiles: &profiles, langs: &langs, lang: &lang, stamp: &stamp };
        match scan_one(root, &ctx, l) {
            Some((mut report, items)) => {
                // "Open in Explorer" ids stay unique when several drives share one page
                shift_oids(&mut report, open_map.len());
                open_map.extend(items);
                reports.push(report);
            }
            None if roots.len() == 1 => return 2,
            None => {}
        }
    }
    if reports.is_empty() {
        return 2;
    }
    let several = reports.len() > 1;
    if several {
        let safe: u64 = reports.iter().map(|r| r["totals"]["safe"].as_u64().unwrap_or(0)).sum();
        println!("\n{}", l.t("cli", "sum_all", &[("n", &reports.len().to_string()), ("size", &l.size(safe))]));
    }
    let report = if several { combine(reports) } else { reports.remove(0) };
    let name_root = if several { "all".to_string() } else { report["root"].as_str().unwrap_or("").to_string() };

    let page = render_html(&report, "");
    let out = match save_page(&page, args.out.as_deref(), &name_root, &stamp, &exe_dir, l) {
        Some(p) => p,
        None => return 1,
    };
    let outs = out.to_string_lossy().to_string();
    println!("\n{}", l.t("cli", "saved", &[("path", outs.as_str())]));
    if let Some(j) = &args.json {
        let text = serde_json::to_string_pretty(&report).unwrap_or_default();
        if let Err(e) = fs::write(j, text) {
            eprintln!("{}", l.t("cli", "write_failed", &[("path", j), ("err", &e.to_string())]));
            return 1;
        }
        println!("{}", l.t("cli", "json_saved", &[("path", j)]));
    }
    if args.no_server {
        if !args.no_open {
            shell_open(&outs);
        }
        return 0;
    }
    serve(&report, open_map, !args.no_open, l)
}

/// Which folders or drives to scan: the one given; all local drives with --all; on a double-click
/// with several drives the user is asked; otherwise the system drive.
fn choose_roots(args: &Args, l: &Lang) -> Option<Vec<String>> {
    // a folder or drive given explicitly wins over --all
    if !args.root.is_empty() {
        let root = normalize_root(&args.root);
        let rp = Path::new(&root);
        if !rp.is_dir() {
            let key = if rp.exists() { "not_a_folder" } else { "not_found" };
            eprintln!("{}", l.t("cli", key, &[("root", &root)]));
            return None;
        }
        return Some(vec![root]);
    }
    let drives = fixed_drives();
    if drives.is_empty() {
        return Some(vec![normalize_root("")]);
    }
    if args.all {
        return Some(drives);
    }
    if drives.len() > 1 && own_console() {
        return Some(ask_drives(&drives, l));
    }
    Some(vec![normalize_root("")])
}

/// "Found drives: C: (…), D: (…). Which to scan? Enter = all, or letters".
fn ask_drives(drives: &[String], l: &Lang) -> Vec<String> {
    let list: Vec<String> = drives
        .iter()
        .map(|d| {
            let name = d.trim_end_matches('\\');
            match disk_usage(d) {
                Some((t, u, _)) => l.t("cli", "drive_item", &[("drive", name), ("used", &l.size(u)), ("total", &l.size(t))]),
                None => name.to_string(),
            }
        })
        .collect();
    println!("{}", l.t("cli", "drives_found", &[("list", &list.join(", "))]));
    loop {
        print!("{}", l.s("cli", "drives_ask"));
        let _ = std::io::stdout().flush();
        let mut s = String::new();
        if std::io::stdin().read_line(&mut s).unwrap_or(0) == 0 {
            return drives.to_vec();
        }
        match pick_drives(&s, drives) {
            Ok(v) => return v,
            Err(x) => println!("{}", l.t("cli", "drives_bad", &[("x", &x)])),
        }
    }
}

/// The drives the user typed: "" = all, "C", "cd", "C D", "C:, E:"… Letters typed in the Russian
/// layout count as the same keys ("с" = C, "в" = D, "у" = E). Err = a letter with no such drive.
pub(crate) fn pick_drives(input: &str, drives: &[String]) -> Result<Vec<String>, String> {
    const RU: &str = "йцукенгшщзфывапролдячсмить";
    const EN: &str = "QWERTYUIOPASDFGHJKLZXCVBNM";
    let mut out: Vec<String> = vec![];
    for c in input.chars().filter(|c| c.is_alphabetic()) {
        let lc = c.to_lowercase().next().unwrap_or(c);
        let key = match RU.chars().position(|r| r == lc) {
            Some(i) => EN.chars().nth(i).unwrap_or(c),
            None => c.to_ascii_uppercase(),
        };
        match drives.iter().find(|d| d.to_ascii_uppercase().starts_with(key)) {
            Some(d) if !out.contains(d) => out.push(d.clone()),
            Some(_) => {}
            None => return Err(c.to_string()),
        }
    }
    Ok(if out.is_empty() { drives.to_vec() } else { out })
}

/// What one scan needs besides the folder.
struct ScanCtx<'a> {
    args: &'a Args,
    kb: &'a KnowledgeBase,
    profiles: &'a [Profile],
    langs: &'a [Lang],
    lang: &'a str,
    stamp: &'a str,
}

/// Scans one folder or drive and builds its report (with the comparison with earlier scans).
/// Also returns the paths behind "Open in Explorer" ids. None after printing the error.
fn scan_one(root: &str, c: &ScanCtx, l: &Lang) -> Option<(Value, Vec<(String, bool)>)> {
    println!("\n{}", l.t("cli", "scanning", &[("root", root), ("n", &c.kb.entries.len().to_string())]));
    let t0 = Instant::now();
    let unknown_min = (c.args.min_gb.max(0.0) * GB as f64) as u64;
    let mut sc = Scanner::new(c.kb, unknown_min, if c.args.quiet { None } else { Some(l) });
    let threads = c.args.threads.unwrap_or_else(|| default_threads(root));
    if !sc.run(root, threads) {
        eprintln!("{}", l.t("cli", "no_access", &[("root", root)]));
        return None;
    }
    let dur = t0.elapsed().as_secs_f64();
    println!("{}", l.t("cli", "done", &[("sec", &format!("{:.0}", dur)), ("dirs", &group_digits(sc.n_dirs)), ("files", &group_digits(sc.n_files)), ("size", &l.size(sc.total))]));
    println!("{}", l.s("cli", "analyzing"));
    let mut report = build_report(&sc, c.kb, root, c.profiles, dur, c.langs, c.lang);
    println!();
    for lv in ["safe", "caution", "danger", "unknown"] {
        println!("{}", l.t("cli", &format!("sum_{}", lv), &[("size", &l.size(report["totals"][lv].as_u64().unwrap_or(0)))]));
    }
    if !c.args.no_history {
        compare_with_history(&mut report, root, c.stamp, l);
    }
    let items = sc.items.iter().map(|it| (it.path.clone(), it.is_file)).collect();
    Some((report, items))
}

/// Adds "what changed since the last scan" to the report and remembers this scan.
fn compare_with_history(report: &mut Value, root: &str, stamp: &str, l: &Lang) {
    let Some(dir) = history_dir() else { return };
    let bases = load_baselines(&dir, root, stamp);
    if let Some((_, prev)) = bases.first() {
        attach(report, prev, true);
        // the page can switch to "a week ago" / "a month ago"
        let all: Vec<Value> = bases.iter().map(|(id, p)| {
            let mut c = compare(report, p, true);
            c["id"] = json!(id);
            c
        }).collect();
        report["baselines"] = json!(all);
        if let Some(d) = used_delta(report) {
            let date = prev["local"].as_str().unwrap_or("?");
            println!("{}", l.t("cli", "since_last", &[("date", date), ("used", &l.size_delta(d))]));
        }
        if sizes_differ(report) {
            println!("{}", l.s("cli", "compare_sizes"));
        }
    }
    let shown = format!("{} {}:{}", &stamp[..10], &stamp[11..13], &stamp[13..15]);
    let _ = save(&dir, root, &snapshot(report, &shown), stamp);
}

/// Writes the HTML page to --out, or to "reports" next to the exe, or to the temp folder
/// (when the exe folder is not writable, e.g. in Program Files). None after printing the error.
fn save_page(page: &str, out: Option<&str>, root: &str, stamp: &str, exe_dir: &Path, l: &Lang) -> Option<PathBuf> {
    if let Some(o) = out {
        let p = std::path::absolute(o).unwrap_or_else(|_| PathBuf::from(o));
        if let Some(d) = p.parent() {
            let _ = fs::create_dir_all(d);
        }
        return match fs::write(&p, page) {
            Ok(()) => Some(p),
            Err(e) => {
                eprintln!("{}", l.t("cli", "write_failed", &[("path", &p.to_string_lossy()), ("err", &e.to_string())]));
                None
            }
        };
    }
    let drive: String = root.chars().filter(|c| c.is_ascii_alphanumeric()).take(10).collect();
    let drive = if drive.is_empty() { "root".to_string() } else { drive };
    let name = format!("diskexplain_{}_{}.html", drive, stamp);
    for dir in [exe_dir.join("reports"), std::env::temp_dir().join("DiskExplain")] {
        let p = dir.join(&name);
        if fs::create_dir_all(&dir).is_ok() && fs::write(&p, page).is_ok() {
            return Some(p);
        }
    }
    eprintln!("{}", l.s("cli", "save_failed"));
    None
}

/// "Scan with DiskExplain" in the right-click menu of folders and drives (current user only,
/// no administrator rights), or its removal.
fn context_menu(install: bool, l: &Lang) -> i32 {
    let label = l.s("cli", "menu_label");
    let result = if install {
        match std::env::current_exe() {
            Ok(exe) => install_context_menu(&exe.to_string_lossy(), &label),
            Err(e) => Err(e.to_string()),
        }
    } else {
        uninstall_context_menu()
    };
    match result {
        Ok(()) => {
            println!("{}", l.t("cli", if install { "menu_installed" } else { "menu_removed" }, &[("label", &label)]));
            0
        }
        Err(e) => {
            eprintln!("{}", l.t("cli", "menu_failed", &[("err", &e)]));
            1
        }
    }
}

/// "Press Enter…" in the language chosen by `run`, for the pause after an error.
static PRESS_ENTER: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args);
    if code != 0 && own_console() {
        // otherwise the error message disappears together with the window
        let text = PRESS_ENTER.get().cloned().unwrap_or_else(|| "Press Enter to close this window.".into());
        eprint!("\n{}", text);
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    std::process::exit(code);
}
