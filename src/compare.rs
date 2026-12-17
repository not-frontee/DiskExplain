//! Comparing two saved reports (--compare OLD NEW): what grew, shrank, appeared or disappeared
//! between them. The result is the usual page of the newer report with "what changed since"
//! the older one, plus a short list in the console.

use super::*;

/// Changes smaller than this are not listed (the same limit as on the page).
const BIG_CHANGE: u64 = 100 * MB;

/// The report data inside a saved page (.html) or a --json file.
pub(crate) fn read_report(path: &str) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    report_from_text(&text)
}

pub(crate) fn report_from_text(text: &str) -> Result<Value, String> {
    let t = text.trim_start_matches('\u{feff}').trim_start();
    let json_text = if t.starts_with('{') {
        t
    } else {
        let not_found = || "no DiskExplain report data in this file".to_string();
        let start = t.find("id=\"data\">").ok_or_else(not_found)? + "id=\"data\">".len();
        let body = &t[start..];
        &body[..body.find("</script>").ok_or_else(not_found)?]
    };
    let v: Value = serde_json::from_str(json_text).map_err(|e| e.to_string())?;
    if v["groups"].is_array() || v["drives"].is_array() {
        Ok(v)
    } else {
        Err("not a DiskExplain report".into())
    }
}

/// The reports of single drives or folders inside a report (a page of several drives has many).
fn parts(v: &Value) -> Vec<Value> {
    match v["drives"].as_array() {
        Some(d) => d.clone(),
        None => vec![v.clone()],
    }
}

/// Adds "what changed since `old`" to `new` (both reports of the same folder or drive).
pub(crate) fn compare_pair(new: &mut Value, old: &Value) {
    let snap = snapshot(old, old["created"].as_str().unwrap_or(""));
    // the disk now says nothing about when the reports were made: no check of folders on it
    attach(new, &snap, false);
    if let Some(o) = new.as_object_mut() {
        // the page must not switch to the history of the newer scan
        o.remove("baselines");
    }
    new["compared"] = json!(true);
}

/// Pairs the parts of `new` with the parts of `old` by their folder and compares each pair.
/// Returns the new report with the comparison and the roots that were compared.
pub(crate) fn compare_values(old: &Value, mut new: Value) -> (Value, Vec<String>) {
    let olds = parts(old);
    let mut news = parts(&new);
    let mut done = vec![];
    for n in news.iter_mut() {
        let root = n["root"].as_str().unwrap_or("").to_string();
        if let Some(o) = olds.iter().find(|o| norm(o["root"].as_str().unwrap_or("")) == norm(&root)) {
            compare_pair(n, o);
            done.push(root);
        }
    }
    if new["drives"].is_array() {
        new["drives"] = json!(news);
    } else if let Some(n) = news.pop() {
        new = n;
    }
    (new, done)
}

/// A group title in the language `code` (titles of unknown folders are plain strings).
fn title_in(t: &Value, code: &str) -> String {
    if let Some(s) = t.as_str() {
        return s.to_string();
    }
    t[code].as_str().or_else(|| t[FALLBACK_LANG].as_str()).or_else(|| t.as_object().and_then(|o| o.values().find_map(|v| v.as_str()))).unwrap_or("?").to_string()
}

/// The biggest changes of a compared report: (change in bytes, title, note).
pub(crate) fn changes(r: &Value, l: &Lang) -> Vec<(i64, String, String)> {
    let mut rows = vec![];
    for g in r["groups"].as_array().into_iter().flatten() {
        let Some(prev) = g.get("prev") else { continue };
        let size = g["size"].as_u64().unwrap_or(0);
        let title = title_in(&g["title"], &l.code);
        match prev.as_u64() {
            None if size >= BIG_CHANGE => rows.push((size as i64, title, l.s("cli", "compare_new"))),
            None => {}
            Some(p) => {
                let d = size as i64 - p as i64;
                if d.unsigned_abs() >= BIG_CHANGE {
                    rows.push((d, title, l.t("cli", "compare_now", &[("size", &l.size(size))])));
                }
            }
        }
    }
    for g in r["gone"].as_array().into_iter().flatten() {
        let size = g["size"].as_u64().unwrap_or(0);
        if size >= BIG_CHANGE {
            let note = if g["maybe"] == json!(true) {
                l.t("cli", "compare_gone_maybe", &[("size", &l.size(r["unknown_min"].as_u64().unwrap_or(GB)))])
            } else {
                l.s("cli", "compare_gone")
            };
            rows.push((-(size as i64), title_in(&g["title"], &l.code), note));
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.0.unsigned_abs()));
    rows
}

/// "2026-12-02 19:28" from an ISO time.
fn short_time(iso: &str) -> String {
    iso.get(..16).unwrap_or(iso).replace('T', " ")
}

/// --compare OLD NEW: prints the biggest changes and saves (and opens) the page of NEW with the
/// changes since OLD.
pub(crate) fn compare_reports(old_path: &str, new_path: &str, args: &Args, exe_dir: &Path, l: &Lang) -> i32 {
    let read = |p: &str| {
        read_report(p).map_err(|e| eprintln!("{}", l.t("cli", "compare_read_failed", &[("path", p), ("err", &e)])))
    };
    let (Ok(old), Ok(new)) = (read(old_path), read(new_path)) else { return 1 };
    // the older one first, whatever the order they were given in
    let created = |v: &Value| parts(v).first().and_then(|p| p["created"].as_str().map(str::to_string)).unwrap_or_default();
    let (old, new) = if created(&old) > created(&new) { (new, old) } else { (old, new) };
    let (report, roots) = compare_values(&old, new);
    if roots.is_empty() {
        let list = |v: &Value| parts(v).iter().map(|p| p["root"].as_str().unwrap_or("?").to_string()).collect::<Vec<_>>().join(", ");
        eprintln!("{}", l.t("cli", "compare_other_root", &[("old", &list(&old)), ("new", &list(&report))]));
        return 1;
    }
    for part in parts(&report).iter().filter(|p| p["compared"] == json!(true)) {
        let root = part["root"].as_str().unwrap_or("");
        let old_time = short_time(part["previous"]["created"].as_str().unwrap_or(""));
        let new_time = short_time(part["created"].as_str().unwrap_or(""));
        println!("\n{}", l.t("cli", "compare_title", &[("root", root), ("old", &old_time), ("new", &new_time)]));
        if let Some(d) = used_delta(part) {
            println!("{}", l.t("cli", "compare_used", &[("used", &l.size_delta(d))]));
        }
        if sizes_differ(part) {
            println!("{}", l.s("cli", "compare_sizes"));
        }
        let rows = changes(part, l);
        if rows.is_empty() {
            println!("{}", l.s("cli", "compare_none"));
        }
        for (d, title, note) in rows.iter().take(15) {
            println!("  {:>9}  {} ({})", l.size_delta(*d), title, note);
        }
    }
    let page = render_html(&report, "");
    let Some(out) = save_page(&page, args.out.as_deref(), "compare", &local_stamp(), exe_dir, l) else { return 1 };
    let outs = out.to_string_lossy().to_string();
    println!("\n{}", l.t("cli", "saved", &[("path", outs.as_str())]));
    if !args.no_open {
        shell_open(&outs);
    }
    0
}
