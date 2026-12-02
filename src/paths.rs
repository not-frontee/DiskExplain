//! Path helpers: normalizing like Python's os.path, wildcards, small text helpers.

use super::*;

// ───────────────────────────── helpers ─────────────────────────────

/// Like Python's os.path.normcase(os.path.normpath(p)) for Windows paths.
pub(crate) fn norm(p: &str) -> String {
    let s = p.replace('/', "\\").to_lowercase();
    let body = s.strip_prefix(r"\\").unwrap_or(&s); // UNC paths start with a double backslash
    if !body.contains("\\\\") && !s.contains("\\.\\") && !s.ends_with("\\.") && !s.contains("\\..") && !s.starts_with('.') {
        let mut s = s;
        while s.len() > 3 && s.ends_with('\\') {
            s.pop();
        }
        return s;
    }
    // slow path: collapse "\\", ".", ".."
    let (prefix, rest) = if let Some(r) = s.strip_prefix("\\\\") {
        ("\\\\".to_string(), r)
    } else if s.len() >= 2 && s.as_bytes()[1] == b':' {
        let abs = s[2..].starts_with('\\');
        (format!("{}{}", &s[..2], if abs { "\\" } else { "" }), &s[2..])
    } else if s.starts_with('\\') {
        ("\\".to_string(), &s[..])
    } else {
        (String::new(), &s[..])
    };
    let mut comps: Vec<&str> = vec![];
    for c in rest.split('\\') {
        match c {
            "" | "." => {}
            ".." => {
                if comps.last().map(|x| *x != "..").unwrap_or(false) {
                    comps.pop();
                } else if prefix.is_empty() {
                    comps.push("..");
                }
            }
            _ => comps.push(c),
        }
    }
    let out = format!("{}{}", prefix, comps.join("\\"));
    if out.is_empty() { ".".to_string() } else { out }
}

pub(crate) fn ncomp(np: &str) -> usize {
    np.trim_end_matches('\\').matches('\\').count() + 1
}

pub(crate) fn is_under(np: &str, parent: &str) -> bool {
    let p = parent.trim_end_matches('\\');
    np == p || (np.len() > p.len() && np.starts_with(p) && np.as_bytes()[p.len()] == b'\\')
}

pub(crate) fn parent_of(p: &str) -> Option<&str> {
    let t = p.trim_end_matches('\\');
    let i = t.rfind('\\')?;
    if i == 0 { return None; }
    Some(&t[..i])
}

/// `*` and `?` wildcard match (like Python's fnmatch without character classes).
pub(crate) fn wild_match(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti, mut star, mut mark) = (0usize, 0usize, usize::MAX, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = ti;
            pi += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Fills {name} placeholders in one pass, so a value that itself contains "{...}" (a folder
/// or program name) is never substituted again.
pub(crate) fn tpl(s: &str, vars: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(s.len() + 32);
    let mut rest = s;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let hit = after.find('}').and_then(|j| vars.iter().find(|(k, _)| *k == &after[..j]).map(|(_, v)| (j, *v)));
        match hit {
            Some((j, v)) => {
                out.push_str(v);
                rest = &after[j + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn real_path(p: &str) -> String {
    match fs::canonicalize(p) {
        Ok(pb) => {
            let s = pb.to_string_lossy().to_string();
            s.strip_prefix("\\\\?\\").map(|x| x.to_string()).unwrap_or(s)
        }
        Err(_) => p.to_string(),
    }
}

pub(crate) fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// UTC timestamp in ISO 8601 for the report (the browser shows it in local time).
pub(crate) fn now_iso() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, m, d, rem / 3600, rem % 3600 / 60, rem % 60)
}
