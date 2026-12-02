//! Scan history: a short summary of every scan is kept, and the next scan of the same folder
//! or drive shows what changed since then (what grew, shrank, appeared or disappeared).
//!
//! Summaries live in %LOCALAPPDATA%\DiskExplain\history, one small JSON file per scan,
//! the last `KEEP` per scanned folder. They hold sizes and paths only, and never leave the PC.

use super::*;

/// How many summaries are kept per scanned folder.
pub(crate) const KEEP: usize = 30;

pub(crate) fn history_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("DiskExplain").join("history"))
}

/// File name prefix for a scanned folder: readable part + hash, e.g. "c_3f2a…" for C:\.
fn root_key(root: &str) -> String {
    let n = norm(root);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325; // FNV-1a
    for b in n.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let readable: String = n.chars().filter(|c| c.is_ascii_alphanumeric()).take(24).collect();
    format!("{}_{:016x}", readable, h)
}

/// The part of a report worth remembering.
pub(crate) fn snapshot(report: &Value, local_time: &str) -> Value {
    let mut groups = Map::new();
    for g in report["groups"].as_array().into_iter().flatten() {
        let Some(key) = g["key"].as_str() else { continue };
        groups.insert(key.to_string(), json!({"size": g["size"], "level": g["level"], "title": g["title"]}));
    }
    json!({
        "root": report["root"], "created": report["created"], "local": local_time,
        "scanned": report["scanned"], "disk": report["disk"], "totals": report["totals"],
        "unknown_min": report["unknown_min"], "groups": groups,
    })
}

/// Saved summaries of `root`, oldest first.
fn saved(dir: &Path, root: &str) -> Vec<PathBuf> {
    let prefix = format!("{}__", root_key(root));
    let mut v: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(rd) => rd
            .map_while(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.file_name().and_then(|n| n.to_str()).map(|n| n.starts_with(&prefix) && n.ends_with(".json")).unwrap_or(false))
            .collect(),
        Err(_) => vec![],
    };
    v.sort(); // the time stamp in the name sorts chronologically
    v
}

/// The latest saved summary of the same folder, if any.
pub(crate) fn load_previous(dir: &Path, root: &str) -> Option<Value> {
    let want = norm(root);
    saved(dir, root).iter().rev().find_map(|p| {
        let v: Value = serde_json::from_str(&fs::read_to_string(p).ok()?).ok()?;
        (norm(v["root"].as_str()?) == want).then_some(v)
    })
}

/// Saves this scan's summary and keeps only the last KEEP of this folder.
/// (These are DiskExplain's own files; the user's files are never touched.)
pub(crate) fn save(dir: &Path, root: &str, snap: &Value, stamp: &str) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}__{}.json", root_key(root), stamp));
    fs::write(&path, snap.to_string())?;
    let all = saved(dir, root);
    if all.len() > KEEP {
        for old in &all[..all.len() - KEEP] {
            let _ = fs::remove_file(old);
        }
    }
    Ok(())
}

/// Adds the comparison with `prev` to the report: "previous" (when and how much), "prev" on every
/// group (its size then; null = new since then) and "gone" (groups that are no longer there).
///
/// Unknown folders are listed only above the "unknown" threshold, so they are compared only when
/// both scans used the same threshold; otherwise they get no "prev" at all (the report shows no
/// change for them). An unknown folder that still exists but fell below the threshold is not "gone".
pub(crate) fn attach(report: &mut Value, prev: &Value) {
    let pg = prev["groups"].as_object().cloned().unwrap_or_default();
    let same_threshold = !prev["unknown_min"].is_null() && prev["unknown_min"] == report["unknown_min"];
    let unknown_path = |key: &str| key.strip_prefix("unknown:").map(|p| p.to_string());
    let mut seen: HashSet<String> = HashSet::new();
    if let Some(groups) = report["groups"].as_array_mut() {
        for g in groups.iter_mut() {
            let key = g["key"].as_str().unwrap_or("").to_string();
            if unknown_path(&key).is_some() && !same_threshold {
                if let Some(o) = g.as_object_mut() {
                    o.remove("prev");
                }
            } else {
                g["prev"] = pg.get(&key).map(|p| p["size"].clone()).unwrap_or(Value::Null);
            }
            seen.insert(key);
        }
    }
    let really_gone = |k: &str| match unknown_path(k) {
        Some(path) => same_threshold && !Path::new(&path).exists(),
        None => true,
    };
    let mut gone: Vec<Value> = pg
        .iter()
        .filter(|(k, p)| !seen.contains(*k) && p["size"].as_u64().unwrap_or(0) >= MB && really_gone(k))
        .map(|(k, p)| json!({"key": k, "title": p["title"], "level": p["level"], "size": p["size"]}))
        .collect();
    gone.sort_by_key(|g| std::cmp::Reverse(g["size"].as_u64().unwrap_or(0)));
    report["gone"] = json!(gone);
    report["previous"] = json!({
        "created": prev["created"], "local": prev["local"], "scanned": prev["scanned"],
        "disk": prev["disk"], "totals": prev["totals"],
    });
}

/// Change of used space since `prev` (disk usage for a whole drive, scanned size otherwise).
pub(crate) fn used_delta(report: &Value) -> Option<i64> {
    let p = &report["previous"];
    if p.is_null() {
        return None;
    }
    let used = |v: &Value, s: &Value| v["used"].as_u64().or_else(|| s.as_u64());
    let now = used(&report["disk"], &report["scanned"])?;
    let before = if report["disk"].is_null() { p["scanned"].as_u64()? } else { used(&p["disk"], &p["scanned"])? };
    Some(now as i64 - before as i64)
}
