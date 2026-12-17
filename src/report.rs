//! Turning scan results into the report data and the HTML page.

use super::*;

/// How sizes are measured, kept in every report and scan summary: since 2.4.0 the space files take
/// on disk with hard links counted once. Earlier reports have none (logical sizes, links twice),
/// so a comparison with them says that part of the change comes from the way of counting.
pub(crate) const SIZES: &str = "on_disk";

/// The report data the HTML page and --json show.
#[allow(clippy::too_many_arguments)] // all of it is needed and comes from different places
pub(crate) fn build_report(sc: &Scanner, kb: &KnowledgeBase, root: &str, profiles: &[Profile], duration: f64, langs: &[Lang], lang: &str) -> Value {
    let items: &[Item] = &sc.items;
    let mut excl: Vec<u64> = items.iter().map(|i| i.size).collect();
    // of that, bytes shared by hard links with folders outside (not freed by deleting this alone)
    let mut excl_shared: Vec<u64> = items.iter().map(|i| i.shared).collect();
    let mut by_path: HashMap<String, usize> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        if it.kind == "kb" && !it.is_file {
            by_path.insert(norm(&it.path), i);
        }
    }
    // own ("exclusive") size: a nested item is subtracted from its nearest ordinary ancestor
    for it in items {
        let mut p = norm(&it.path);
        while let Some(par) = parent_of(&p).map(|s| s.to_string()) {
            p = par;
            if let Some(&a) = by_path.get(&p) {
                excl[a] = excl[a].saturating_sub(it.size);
                excl_shared[a] = excl_shared[a].saturating_sub(it.shared);
                break;
            }
        }
    }
    // the guesses walk every unknown folder again: do them in parallel, as the scan
    let guesser = Some(Guesser::new(profiles, root));
    let mut facts: HashMap<&str, Facts> = HashMap::new();
    if let Some(gu) = &guesser {
        use rayon::prelude::*;
        let unknown: Vec<&str> = items.iter().filter(|it| it.kind == "unknown").map(|it| it.path.as_str()).collect();
        let collect = || unknown.par_iter().map(|p| (*p, gu.collect(p))).collect::<Vec<_>>();
        let done = match rayon::ThreadPoolBuilder::new().num_threads(sc.threads).build() {
            Ok(pool) => pool.install(collect),
            Err(_) => unknown.iter().map(|p| (*p, gu.collect(p))).collect(),
        };
        facts.extend(done);
    }
    let mut order: Vec<String> = vec![];
    let mut groups: HashMap<String, Value> = HashMap::new();
    for (k, it) in items.iter().enumerate() {
        let key = if it.kind == "unknown" { format!("unknown:{}", it.path) } else { format!("{}:{}", it.kind, kb.entries[it.entry.unwrap()].id) };
        if !groups.contains_key(&key) {
            let g = if it.kind == "unknown" {
                let title = it.path.trim_end_matches('\\').rsplit('\\').next().unwrap_or(&it.path).to_string();
                let mut g = json!({"key": key, "kind": "unknown", "level": "unknown", "category": "unknown", "title": title,
                       "what": "", "how": "", "members": []});
                if let Some(f) = facts.get(it.path.as_str()) {
                    let (mut gs, mut evs) = (Map::new(), Map::new());
                    for l in langs {
                        let (h, e) = Guesser::describe(f, l);
                        gs.insert(l.code.clone(), json!(h));
                        evs.insert(l.code.clone(), json!(e));
                    }
                    g["guess"] = Value::Object(gs);
                    g["evidence"] = Value::Object(evs);
                }
                g
            } else {
                let e = &kb.entries[it.entry.unwrap()];
                let per = |field: &str| -> Value { Value::Object(langs.iter().map(|l| (l.code.clone(), json!(kb.text(e, field, &l.code)))).collect()) };
                json!({"key": key, "kind": it.kind, "level": e.level, "id": e.id, "category": e.category,
                       "title": per("title"), "what": per("what"), "how": per("how"), "members": []})
            };
            groups.insert(key.clone(), g);
            order.push(key.clone());
        }
        let top: Vec<Value> = it.top.iter().map(|(n, s)| json!([n, s])).collect();
        groups.get_mut(&key).unwrap()["members"].as_array_mut().unwrap().push(json!({
            "oid": k + 1, "path": it.path, "size": it.size, "total": it.total, "excl": excl[k], "shared": excl_shared[k], "nfiles": it.nfiles,
            "top": top, "inaccessible": it.inaccessible, "is_file": it.is_file}));
    }
    let mut out: Vec<Value> = vec![];
    let mut totals: HashMap<String, u64> = ["safe", "caution", "danger", "unknown"].iter().map(|s| (s.to_string(), 0)).collect();
    // safe folders' bytes that are hard links of files kept elsewhere: not counted as "can be freed"
    let mut shared_safe = 0u64;
    for key in order {
        let mut g = groups.remove(&key).unwrap();
        let mut ms: Vec<Value> = g["members"].as_array().unwrap().clone();
        ms.sort_by_key(|m| std::cmp::Reverse(m["size"].as_u64()));
        let paths: Vec<String> = ms.iter().map(|m| norm(m["path"].as_str().unwrap_or(""))).collect();
        let pset: HashSet<&String> = paths.iter().collect();
        let mut size = 0u64;
        for (m, p) in ms.iter().zip(paths.iter()) {
            let mut q = p.clone();
            let mut nested = false;
            while let Some(par) = parent_of(&q).map(|s| s.to_string()) {
                q = par;
                if pset.contains(&q) {
                    nested = true;
                    break;
                }
            }
            if !nested {
                size += m["size"].as_u64().unwrap_or(0);
            }
        }
        let ex: u64 = ms.iter().map(|m| m["excl"].as_u64().unwrap_or(0)).sum();
        let exsh: u64 = ms.iter().map(|m| m["shared"].as_u64().unwrap_or(0)).sum::<u64>().min(ex);
        let inacc = ms.iter().all(|m| m["inaccessible"].as_bool().unwrap_or(false));
        if g["level"] == "safe" {
            totals.insert("safe".into(), totals["safe"] + ex - exsh);
            shared_safe += exsh;
        } else {
            *totals.get_mut(g["level"].as_str().unwrap()).unwrap() += ex;
        }
        g["members"] = json!(ms);
        g["size"] = json!(size);
        g["excl"] = json!(ex);
        g["shared"] = json!(exsh);
        g["inaccessible"] = json!(inacc);
        out.push(g);
    }
    out.sort_by_key(|g| std::cmp::Reverse(g["size"].as_u64()));
    let classified: u64 = totals.values().sum();
    let is_drive_root = root.len() == 3 && root.ends_with(":\\");
    let du = if is_drive_root { disk_usage(root) } else { None };
    let mut inacc = sc.inaccessible.clone();
    inacc.sort_by_key(|a| (a.matches('\\').count(), a.to_lowercase()));
    inacc.truncate(40);
    json!({
        "version": VERSION, "sizes": SIZES, "root": root, "created": now_iso(), "duration": (duration * 10.0).round() / 10.0,
        "disk": du.map(|(t, u, f)| json!({"total": t, "used": u, "free": f})),
        "scanned": sc.total, "cloud": sc.cloud, "hardlinks": sc.hardlinks, "n_dirs": sc.n_dirs, "n_files": sc.n_files, "n_inacc": sc.n_inacc,
        "inaccessible": inacc, "is_admin": is_admin(), "totals": totals,
        "other": sc.total.saturating_sub(classified + shared_safe), "shared": shared_safe,
        "unaccounted": du.map(|(_, u, _)| u.saturating_sub(sc.total)).unwrap_or(0),
        "unknown_min": sc.unknown_min, "groups": out, "lang": lang, "fallback": FALLBACK_LANG, "base": kb.base_lang,
        "langs": Value::Object(langs.iter().map(|l| (l.code.clone(), l.for_report())).collect()),
        // for "Help the knowledge base": the user's own folders become %VARIABLES% before anything
        // leaves the PC, and where to send it
        "anon": anon_vars(profiles), "repo": env!("CARGO_PKG_REPOSITORY"),
    })
}

/// [path, "%VAR%"] pairs, longest path first, to replace the start of a path with a variable.
fn anon_vars(profiles: &[Profile]) -> Value {
    let mut v: Vec<(String, String)> = ["LOCALAPPDATA", "APPDATA", "TEMP", "USERPROFILE", "PROGRAMDATA", "PROGRAMFILES(X86)", "PROGRAMFILES", "WINDIR"]
        .iter()
        .filter_map(|k| profiles.first()?.get(*k).map(|p| (p.clone(), format!("%{}%", k))))
        .collect();
    v.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
    json!(v.into_iter().map(|(p, k)| json!([p, k])).collect::<Vec<_>>())
}

/// "Open in Explorer" ids of a report moved by `by` (several drives share one list of paths).
pub(crate) fn shift_oids(report: &mut Value, by: usize) {
    if by == 0 {
        return;
    }
    for g in report["groups"].as_array_mut().into_iter().flatten() {
        for m in g["members"].as_array_mut().into_iter().flatten() {
            if let Some(o) = m["oid"].as_u64() {
                m["oid"] = json!(o + by as u64);
            }
        }
    }
}

/// Several drives in one page: {"drives": [report, …]} plus what they share (languages once).
/// The page shows each drive and "All drives" (the same folder kind on several drives = one card).
pub(crate) fn combine(mut reports: Vec<Value>) -> Value {
    let first = reports[0].clone();
    for r in reports.iter_mut() {
        if let Some(o) = r.as_object_mut() {
            o.remove("langs");
        }
    }
    let mut out = json!({ "drives": reports });
    for k in ["langs", "lang", "fallback", "base", "anon", "repo", "version", "created", "is_admin", "unknown_min"] {
        out[k] = first[k].clone();
    }
    out
}

pub(crate) fn render_html(report: &Value, token: &str) -> String {
    // "<" only occurs inside JSON strings, where < means the same character: this way no
    // file name can end the <script> block or open an HTML comment inside it
    let data = report.to_string().replace('<', "\\u003c");
    // data goes in last: otherwise a path containing "__TOKEN__" would break the page
    TEMPLATE.replace("__TOKEN__", token).replace("__DATA__", &data)
}
