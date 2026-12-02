//! Interface languages (lang/*.json).

use super::*;

// ───────────────────────────── languages ─────────────────────────────

pub(crate) struct Lang {
    pub(crate) code: String,
    pub(crate) data: Value,
}

impl Lang {
    /// A text of this language; when a lang file next to the exe is older and lacks the key,
    /// the built-in English text is used instead of showing the bare key.
    pub(crate) fn s(&self, section: &str, key: &str) -> String {
        if let Some(v) = self.data[section][key].as_str() {
            return v.to_string();
        }
        static EN: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
        let en = EN.get_or_init(|| {
            EMBEDDED_LANGS.iter().filter_map(|t| parse_lang(t).ok()).find(|l| l.code == FALLBACK_LANG).map(|l| l.data).unwrap_or(Value::Null)
        });
        en[section][key].as_str().unwrap_or(key).to_string()
    }
    pub(crate) fn t(&self, section: &str, key: &str, vars: &[(&str, &str)]) -> String {
        tpl(&self.s(section, key), vars)
    }
    pub(crate) fn size(&self, n: u64) -> String {
        let units: Vec<String> = self.data["units"].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
        let dec = self.data["decimal"].as_str().unwrap_or(".");
        let u = |i: usize| units.get(i).cloned().unwrap_or_default();
        if n >= GB {
            let v = n as f64 / GB as f64;
            let s = if v >= 100.0 { format!("{:.0}", v) } else { format!("{:.1}", v) };
            format!("{} {}", s.replace('.', dec), u(3))
        } else if n >= MB {
            format!("{} {}", (n as f64 / MB as f64).round(), u(2))
        } else if n >= 1024 {
            format!("{} {}", (n as f64 / 1024.0).round(), u(1))
        } else {
            format!("{} {}", n, u(0))
        }
    }
    /// A size change with its sign: "+1.2 GB", "−300 MB".
    pub(crate) fn size_delta(&self, d: i64) -> String {
        format!("{}{}", if d < 0 { "−" } else { "+" }, self.size(d.unsigned_abs()))
    }

    pub(crate) fn for_report(&self) -> Value {
        let mut m = Map::new();
        for k in ["code", "name", "locale", "decimal", "units", "levels", "categories", "report"] {
            m.insert(k.to_string(), self.data[k].clone());
        }
        Value::Object(m)
    }
}

fn parse_lang(text: &str) -> Result<Lang, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let code = v["code"].as_str().ok_or("no \"code\"")?.to_string();
    Ok(Lang { code, data: v })
}

/// The languages from a `lang` folder next to the exe, else the built-in ones. A broken file is
/// reported and skipped; if none of the files works, the built-in languages are used.
pub(crate) fn load_languages(exe_dir: &Path) -> Vec<Lang> {
    let mut langs: Vec<Lang> = vec![];
    if let Ok(rd) = fs::read_dir(exe_dir.join("lang")) {
        for e in rd.map_while(Result::ok) {
            let p = e.path();
            if p.extension().map(|x| x == "json").unwrap_or(false) {
                match fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| parse_lang(&t)) {
                    Ok(l) => langs.push(l),
                    Err(err) => eprintln!("{}: {}", p.display(), err), // no language chosen yet
                }
            }
        }
    }
    if langs.is_empty() {
        langs = EMBEDDED_LANGS.iter().filter_map(|t| parse_lang(t).ok()).collect();
    }
    langs.sort_by(|a, b| a.code.cmp(&b.code));
    langs
}
