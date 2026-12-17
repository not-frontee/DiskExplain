//! Scan history: a short summary of every scan is kept, and the next scan of the same folder
//! or drive shows what changed since then (what grew, shrank, appeared or disappeared).
//!
//! Summaries live in %LOCALAPPDATA%\DiskExplain\history, one small JSON file per scan,
//! the last `KEEP` per scanned folder. They hold sizes and paths only, and never leave the PC.

use super::*;

/// How many latest summaries are kept per scanned folder…
pub(crate) const KEEP: usize = 30;
/// …and, older than those, one per day for this many more days (for "a month ago").
pub(crate) const KEEP_DAYS: usize = 90;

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
        // a newer version knows more folders: comparing with an older one is not quite fair
        "version": report["version"], "sizes": report["sizes"],
    })
}

/// "2026-12-02_192810" from "c_…__2026-12-02_192810.json".
fn stamp_of(p: &Path) -> Option<String> {
    let n = p.file_stem()?.to_str()?;
    Some(n.rsplit_once("__")?.1.to_string())
}

/// Day number of a "YYYY-MM-DD…" stamp (days since 1970-01-01).
fn day_number(s: &str) -> Option<i64> {
    let (y, m, d): (i64, i64, i64) = (s.get(0..4)?.parse().ok()?, s.get(5..7)?.parse().ok()?, s.get(8..10)?.parse().ok()?);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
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
#[cfg(test)]
pub(crate) fn load_previous(dir: &Path, root: &str) -> Option<Value> {
    load_baselines(dir, root, "").into_iter().next().map(|(_, v)| v)
}

/// What this scan can be compared with: the last scan, the newest one at least a week old and
/// the newest one at least a month old (each only if there is one and it differs from the
/// previous choice). `now` is the current local stamp ("YYYY-MM-DD_HHMMSS").
pub(crate) fn load_baselines(dir: &Path, root: &str, now: &str) -> Vec<(&'static str, Value)> {
    let want = norm(root);
    let today = day_number(now);
    let read = |p: &PathBuf| -> Option<Value> {
        let v: Value = serde_json::from_str(&fs::read_to_string(p).ok()?).ok()?;
        (norm(v["root"].as_str()?) == want).then_some(v)
    };
    let files: Vec<PathBuf> = saved(dir, root).into_iter().rev().collect(); // newest first
    let mut out = vec![];
    let mut last_age = -1i64;
    let mut from = 0;
    for (id, min_age) in [("last", 0i64), ("week", 7), ("month", 30)] {
        if min_age > 0 && last_age >= min_age {
            continue; // the previous choice is already that old
        }
        for (i, p) in files.iter().enumerate().skip(from) {
            let age = match (today, stamp_of(p).as_deref().and_then(day_number)) {
                (Some(t), Some(d)) => t - d,
                _ if min_age == 0 => 0,
                _ => continue,
            };
            if age < min_age {
                continue;
            }
            if let Some(v) = read(p) {
                out.push((id, v));
                last_age = age;
                from = i + 1;
                break;
            }
        }
    }
    out
}

/// Saves this scan's summary and keeps only the last KEEP of this folder.
/// (These are DiskExplain's own files; the user's files are never touched.)
pub(crate) fn save(dir: &Path, root: &str, snap: &Value, stamp: &str) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}__{}.json", root_key(root), stamp));
    fs::write(&path, snap.to_string())?;
    let all = saved(dir, root);
    if all.len() > KEEP {
        // older than the last KEEP: one per day (the day's last scan), for "a month ago"
        let (old, recent) = all.split_at(all.len() - KEEP);
        let day = |p: &PathBuf| stamp_of(p).and_then(|s| s.get(..10).map(str::to_string));
        let mut days: HashSet<String> = recent.iter().filter_map(day).collect();
        let mut kept = 0;
        for p in old.iter().rev() {
            match day(p) {
                Some(d) if kept < KEEP_DAYS && days.insert(d.clone()) => kept += 1,
                _ => {
                    let _ = fs::remove_file(p);
                }
            }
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
/// `live`: the report is a scan made just now, so the disk tells whether such a folder still
/// exists. Otherwise (two saved reports) the disk may have changed since, or be another PC's:
/// those folders are listed as "gone or now below the threshold" ("maybe").
pub(crate) fn attach(report: &mut Value, prev: &Value, live: bool) {
    let c = compare(report, prev, live);
    if let Some(groups) = report["groups"].as_array_mut() {
        for g in groups.iter_mut() {
            let key = g["key"].as_str().unwrap_or("").to_string();
            match c["prev"].get(&key) {
                Some(v) => g["prev"] = v.clone(),
                None => {
                    if let Some(o) = g.as_object_mut() {
                        o.remove("prev");
                    }
                }
            }
        }
    }
    report["gone"] = c["gone"].clone();
    report["previous"] = c["previous"].clone();
}

/// The comparison with `prev` without changing the report: {"prev": {group key: size then or
/// null}, "gone": [...], "previous": {...}}. The page switches between several of these.
pub(crate) fn compare(report: &Value, prev: &Value, live: bool) -> Value {
    let pg = prev["groups"].as_object().cloned().unwrap_or_default();
    let same_threshold = !prev["unknown_min"].is_null() && prev["unknown_min"] == report["unknown_min"];
    let unknown_path = |key: &str| key.strip_prefix("unknown:").map(|p| p.to_string());
    let mut seen: HashSet<String> = HashSet::new();
    let mut prevs = Map::new();
    for g in report["groups"].as_array().into_iter().flatten() {
        let key = g["key"].as_str().unwrap_or("").to_string();
        if unknown_path(&key).is_none() || same_threshold {
            prevs.insert(key.clone(), pg.get(&key).map(|p| p["size"].clone()).unwrap_or(Value::Null));
        }
        seen.insert(key);
    }
    // Some(maybe): listed as gone; maybe = it may only have fallen below the threshold
    let gone_how = |k: &str| match unknown_path(k) {
        Some(_) if !same_threshold => None,
        Some(path) if live => (!Path::new(&path).exists()).then_some(false),
        Some(_) => Some(true),
        None => Some(false),
    };
    let mut gone: Vec<Value> = pg
        .iter()
        .filter(|(k, p)| !seen.contains(*k) && p["size"].as_u64().unwrap_or(0) >= MB)
        .filter_map(|(k, p)| {
            let maybe = gone_how(k)?;
            let mut g = json!({"key": k, "title": p["title"], "level": p["level"], "size": p["size"]});
            if maybe {
                g["maybe"] = json!(true);
            }
            Some(g)
        })
        .collect();
    gone.sort_by_key(|g| std::cmp::Reverse(g["size"].as_u64().unwrap_or(0)));
    json!({
        "prev": prevs, "gone": gone,
        "previous": {
            "created": prev["created"], "local": prev["local"], "scanned": prev["scanned"],
            "disk": prev["disk"], "totals": prev["totals"], "version": prev["version"], "sizes": sizes_of(prev),
        },
    })
}

/// How an earlier report or summary measured sizes. 2.4.0 already counted on disk but did not
/// say so yet: its reports are taken as SIZES too.
pub(crate) fn sizes_of(prev: &Value) -> Value {
    if !prev["sizes"].is_null() {
        return prev["sizes"].clone();
    }
    let v: Vec<u32> = prev["version"].as_str().unwrap_or("").split('.').map(|x| x.parse().unwrap_or(0)).collect();
    if v.len() >= 2 && (v[0], v[1]) >= (2, 4) {
        json!(SIZES)
    } else {
        Value::Null
    }
}

/// true when the earlier scan measured sizes another way (before 2.4.0): folders with hard links
/// or compressed files then look smaller now only because of that.
pub(crate) fn sizes_differ(report: &Value) -> bool {
    !report["previous"].is_null() && report["previous"]["sizes"] != report["sizes"]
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
