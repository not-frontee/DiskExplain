//! Walking the disk: the single-threaded and the multi-threaded scanner (same result).

use super::*;

// ───────────────────────────── scanner ─────────────────────────────

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Item {
    pub(crate) kind: &'static str,
    pub(crate) entry: Option<usize>,
    pub(crate) path: String,
    pub(crate) size: u64,
    pub(crate) total: u64,
    pub(crate) nfiles: u64,
    pub(crate) top: Vec<(String, u64)>,
    pub(crate) inaccessible: bool,
    pub(crate) is_file: bool,
}

pub(crate) struct Frame {
    pub(crate) it: fs::ReadDir,
    pub(crate) path: String,
    pub(crate) npath: String,
    pub(crate) depth: usize,
    pub(crate) entry: Option<usize>,
    pub(crate) explained: bool,
    pub(crate) files: u64,
    pub(crate) fcov: u64,
    pub(crate) dsize: u64,
    pub(crate) dcov: u64,
    pub(crate) nfiles: u64,
    pub(crate) children: Vec<(String, u64, u64)>,
}

pub(crate) struct Scanner<'a> {
    pub(crate) kb: &'a KnowledgeBase,
    pub(crate) unknown_min: u64,
    pub(crate) progress: Option<&'a Lang>,
    pub(crate) items: Vec<Item>,
    pub(crate) inaccessible: Vec<String>,
    pub(crate) n_inacc: u64,
    pub(crate) n_dirs: u64,
    pub(crate) n_files: u64,
    pub(crate) cloud: u64,
    pub(crate) total: u64,
    pub(crate) active: HashMap<usize, u32>,
    pub(crate) explained_depth: u32,
    pub(crate) last_tick: Instant,
    /// threads used by the scan; the guesses later use the same number
    pub(crate) threads: usize,
}

impl<'a> Scanner<'a> {
    pub(crate) fn new(kb: &'a KnowledgeBase, unknown_min: u64, progress: Option<&'a Lang>) -> Scanner<'a> {
        Scanner {
            kb,
            unknown_min: unknown_min.max(MIN_ITEM), // a 0 threshold would list empty folders
            progress,
            items: vec![], inaccessible: vec![], n_inacc: 0, n_dirs: 0, n_files: 0, cloud: 0, total: 0,
            active: HashMap::new(), explained_depth: 0, last_tick: Instant::now(), threads: 1,
        }
    }

    pub(crate) fn open(&mut self, path: String, depth: usize) -> Option<Frame> {
        let npath = norm(&path);
        let lname = npath.rsplit('\\').next().unwrap_or("").to_string();
        let entry = if depth > 0 { self.kb.match_dir(&npath, &lname, Path::new(&path), &|i| self.active.get(&i).copied().unwrap_or(0) > 0, self.explained_depth > 0) } else { None };
        let it = match fs::read_dir(&path) {
            Ok(it) => it,
            Err(_) => {
                self.n_inacc += 1;
                if self.inaccessible.len() < 5000 {
                    self.inaccessible.push(path.clone());
                }
                if let Some(i) = entry {
                    if !self.kb.entries[i].container {
                        self.items.push(Item { kind: "kb", entry: Some(i), path, size: 0, total: 0, nfiles: 0, top: vec![], inaccessible: true, is_file: false });
                    }
                }
                return None;
            }
        };
        let mut explained = false;
        if let Some(i) = entry {
            *self.active.entry(i).or_insert(0) += 1;
            if !self.kb.entries[i].container {
                explained = true;
                self.explained_depth += 1;
            }
        }
        self.n_dirs += 1;
        Some(Frame { it, path, npath, depth, entry, explained, files: 0, fcov: 0, dsize: 0, dcov: 0, nfiles: 0, children: vec![] })
    }

    pub(crate) fn close(&mut self, mut f: Frame, parent: Option<&mut Frame>) {
        let size = f.files + f.dsize;
        let mut covered = f.fcov + f.dcov;
        let parent_ok = parent.as_ref().map(|p| p.depth == 0 || p.entry.map(|i| self.kb.entries[i].container).unwrap_or(false)).unwrap_or(false);
        if let Some(i) = f.entry {
            *self.active.get_mut(&i).unwrap() -= 1;
            if f.explained {
                self.explained_depth -= 1;
            }
        }
        covered = finish_dir(self.kb, self.unknown_min, &f.path, f.depth, f.entry, self.explained_depth > 0, parent_ok, size, covered, f.nfiles, &mut f.children, &mut self.items);
        match parent {
            Some(p) => {
                p.dsize += size;
                p.dcov += covered;
                p.nfiles += f.nfiles;
                if size >= RETAIN_CHILD {
                    let name = f.path.trim_end_matches('\\').rsplit('\\').next().unwrap_or("").to_string();
                    p.children.push((name, size, size - covered));
                }
            }
            None => self.total = size,
        }
    }

    pub(crate) fn tick(&mut self, path: &str) {
        let Some(l) = self.progress else { return };
        if self.last_tick.elapsed().as_millis() < 500 {
            return;
        }
        self.last_tick = Instant::now();
        print_progress(l, self.n_dirs, self.n_files, path);
    }

    pub(crate) fn run(&mut self, root: &str) -> bool {
        let Some(rf) = self.open(root.to_string(), 0) else { return false };
        let mut stack = vec![rf];
        let mut counter: u64 = 0;
        while let Some(f) = stack.last_mut() {
            match f.it.next() {
                None | Some(Err(_)) => {
                    let done = stack.pop().unwrap();
                    let parent = stack.last_mut();
                    self.close(done, parent);
                }
                // an error while listing ends the folder: retrying the
                // same failing call could loop forever (e.g. a drive that was unplugged)
                Some(Ok(de)) => {
                    counter += 1;
                    if counter.is_multiple_of(4000) {
                        let p = f.path.clone();
                        self.tick(&p);
                    }
                    let ft = match de.file_type() { Ok(t) => t, Err(_) => continue };
                    if ft.is_symlink() {
                        continue; // symlinks and junctions are not followed
                    }
                    if ft.is_dir() {
                        let depth = stack.last().unwrap().depth + 1;
                        let child = de.path().to_string_lossy().to_string();
                        if let Some(cf) = self.open(child, depth) {
                            stack.push(cf);
                        }
                        continue;
                    }
                    let md = match de.metadata() { Ok(m) => m, Err(_) => continue };
                    let f = stack.last_mut().unwrap();
                    let (size, cloud) = counted_size(md.len(), md.file_attributes(), || de.path().to_string_lossy().to_string());
                    self.cloud += cloud;
                    f.files += size;
                    f.nfiles += 1;
                    self.n_files += 1;
                    if let Some(i) = kb_file(self.kb, &f.npath, &de.file_name()) {
                        f.fcov += size;
                        self.items.push(Item::file(i, de.path().to_string_lossy().to_string(), size));
                    }
                }
            }
        }
        if self.progress.is_some() {
            eprint!("\r{:<w$}\r", "", w = progress_width());
        }
        true
    }
}

/// The size a file is counted with, and its size if it is only in the cloud (OneDrive and the
/// like: counted as 0, it takes no space). Big compressed or sparse files (.vhdx…) are counted with
/// their real size on disk.
pub(crate) fn counted_size(len: u64, attrs: u32, path: impl FnOnce() -> String) -> (u64, u64) {
    if attrs & FA_CLOUD != 0 {
        return (0, len);
    }
    if attrs & (FA_SPARSE | FA_COMPRESSED) != 0 && len >= 64 * MB {
        if let Some(a) = allocated_size(&path()) {
            return (a, 0);
        }
    }
    (len, 0)
}

/// The knowledge base entry of a single file (the "files" field), when this one is listed.
pub(crate) fn kb_file(kb: &KnowledgeBase, dir_npath: &str, name: &std::ffi::OsStr) -> Option<usize> {
    if !kb.file_dirs.contains(dir_npath) {
        return None;
    }
    let key = format!("{}\\{}", dir_npath.trim_end_matches('\\'), name.to_string_lossy().to_lowercase());
    kb.files.get(&key).copied()
}

impl Item {
    /// A single file from the knowledge base.
    pub(crate) fn file(entry: usize, path: String, size: u64) -> Item {
        Item { kind: "kb", entry: Some(entry), path, size, total: size, nfiles: 1, top: vec![], inaccessible: false, is_file: true }
    }
}

pub(crate) fn print_progress(l: &Lang, dirs: u64, files: u64, path: &str) {
    let line = l.t("cli", "progress", &[("dirs", &group_digits(dirs)), ("files", &group_digits(files)), ("path", "\u{1}")]);
    eprint!("\r{}", progress_line(&line, path, progress_width()));
    let _ = std::io::stderr().flush();
}

/// Characters the progress line may take: one less than the console width, so it never wraps
/// (a wrapped line is not overwritten by "\r" and the window fills with copies of it).
pub(crate) fn progress_width() -> usize {
    console_width().unwrap_or(80).clamp(20, 400) - 1
}

/// The progress line (`template` with \u{1} where the path goes) fitted into exactly `width`
/// characters: a long path is shortened from the left ("…\Google\Chrome"), the rest padded.
pub(crate) fn progress_line(template: &str, path: &str, width: usize) -> String {
    let fixed = template.chars().count().saturating_sub(1);
    let room = width.saturating_sub(fixed);
    let n = path.chars().count();
    let p: String = if n <= room {
        path.to_string()
    } else if room > 1 {
        format!("…{}", path.chars().skip(n - (room - 1)).collect::<String>())
    } else {
        String::new()
    };
    let line: String = template.replace('\u{1}', &p).chars().take(width).collect();
    format!("{:<w$}", line, w = width)
}

/// What a finished folder adds to the report (shared by both scanners).
/// Returns how many of its bytes are now explained ("covered").
#[allow(clippy::too_many_arguments)]
pub(crate) fn finish_dir(kb: &KnowledgeBase, unknown_min: u64, path: &str, depth: usize, entry: Option<usize>, ancestors_explained: bool, parent_ok: bool,
              size: u64, covered: u64, nfiles: u64, children: &mut [(String, u64, u64)], items: &mut Vec<Item>) -> u64 {
    if let Some(i) = entry {
        if kb.entries[i].container {
            let residual = size.saturating_sub(covered);
            if residual >= MIN_ITEM {
                children.sort_by_key(|c| std::cmp::Reverse(c.2));
                let top = children.iter().take(8).filter(|c| c.2 > 0).map(|c| (c.0.clone(), c.2)).collect();
                items.push(Item { kind: "container", entry: Some(i), path: path.to_string(), size: residual, total: size, nfiles, top, inaccessible: false, is_file: false });
            }
        } else if size >= MIN_ITEM {
            children.sort_by_key(|c| std::cmp::Reverse(c.1));
            let top = children.iter().take(8).map(|c| (c.0.clone(), c.1)).collect();
            items.push(Item { kind: "kb", entry: Some(i), path: path.to_string(), size, total: size, nfiles, top, inaccessible: false, is_file: false });
        }
        return size;
    }
    if depth > 0 && !ancestors_explained && size.saturating_sub(covered) >= unknown_min && parent_ok {
        // unknown space is reported at the program level, not split into deep subfolders
        children.sort_by_key(|c| std::cmp::Reverse(c.2));
        let top = children.iter().take(8).filter(|c| c.2 > 0).map(|c| (c.0.clone(), c.2)).collect();
        items.push(Item { kind: "unknown", entry: None, path: path.to_string(), size: size - covered, total: size, nfiles, top, inaccessible: false, is_file: false });
        return size;
    }
    covered
}

// ───────────────────── multi-threaded scanner ─────────────────────
//
// Each folder is scanned by one task; its subfolders are scanned in parallel (work stealing).
// Everything a folder needs from above (KB entries of the folders it is inside, whether one of
// them is already explained) is passed down, so tasks share no mutable state. Results are joined
// back in directory order, so the report is exactly the same as with the single-threaded scanner.

/// Everything found in one folder and below, in the order the single-threaded scanner finds it.
#[derive(Default)]
pub(crate) struct Sub {
    pub(crate) items: Vec<Item>,
    pub(crate) inaccessible: Vec<String>,
    pub(crate) n_inacc: u64,
    pub(crate) n_dirs: u64,
    pub(crate) n_files: u64,
    pub(crate) cloud: u64,
}

impl Sub {
    pub(crate) fn append(&mut self, o: Sub) {
        self.items.extend(o.items);
        let room = 5000usize.saturating_sub(self.inaccessible.len());
        self.inaccessible.extend(o.inaccessible.into_iter().take(room));
        self.n_inacc += o.n_inacc;
        self.n_dirs += o.n_dirs;
        self.n_files += o.n_files;
        self.cloud += o.cloud;
    }
}

/// Totals of an opened folder, for its parent.
pub(crate) struct Opened {
    pub(crate) size: u64,
    pub(crate) covered: u64,
    pub(crate) nfiles: u64,
    pub(crate) name: String,
}

pub(crate) enum DirEnt {
    File { name: std::ffi::OsString, len: u64, attrs: u32 },
    Dir(String),
}

pub(crate) struct ParScan<'a> {
    pub(crate) kb: &'a KnowledgeBase,
    pub(crate) unknown_min: u64,
    pub(crate) progress: Option<&'a Lang>,
    pub(crate) dirs: std::sync::atomic::AtomicU64,
    pub(crate) files: std::sync::atomic::AtomicU64,
    pub(crate) last_tick: std::sync::Mutex<Instant>,
}

impl<'a> ParScan<'a> {
    pub(crate) fn tick(&self, path: &str) {
        let Some(l) = self.progress else { return };
        let Ok(mut last) = self.last_tick.try_lock() else { return };
        if last.elapsed().as_millis() < 500 {
            return;
        }
        *last = Instant::now();
        use std::sync::atomic::Ordering::Relaxed;
        print_progress(l, self.dirs.load(Relaxed), self.files.load(Relaxed), path);
    }

    /// Opens and scans one folder with everything inside it (like Scanner::open + the loop + close).
    /// `anc`: KB entries of the folders above, `explained`: one of them is a non-container entry,
    /// `parent_ok`: the parent is the scan root or a container (unknown space may be reported here).
    pub(crate) fn visit(&self, path: String, depth: usize, anc: &[usize], explained: bool, parent_ok: bool) -> (Sub, Option<Opened>) {
        use rayon::prelude::*;
        use std::sync::atomic::Ordering::Relaxed;
        let kb = self.kb;
        let mut sub = Sub::default();
        let npath = norm(&path);
        let entry = if depth > 0 {
            let lname = npath.rsplit('\\').next().unwrap_or("").to_string();
            kb.match_dir(&npath, &lname, Path::new(&path), &|i| anc.contains(&i), explained)
        } else {
            None
        };
        let rd = match fs::read_dir(&path) {
            Ok(rd) => rd,
            Err(_) => {
                sub.n_inacc += 1;
                sub.inaccessible.push(path.clone());
                if let Some(i) = entry {
                    if !kb.entries[i].container {
                        sub.items.push(Item { kind: "kb", entry: Some(i), path, size: 0, total: 0, nfiles: 0, top: vec![], inaccessible: true, is_file: false });
                    }
                }
                return (sub, None);
            }
        };
        sub.n_dirs += 1;
        let n = self.dirs.fetch_add(1, Relaxed);
        if n.is_multiple_of(2000) {
            self.tick(&path);
        }
        let mut ents: Vec<DirEnt> = vec![];
        // map_while: an error ends the listing (see Scanner::run)
        for de in rd.map_while(Result::ok) {
            let Ok(ft) = de.file_type() else { continue };
            if ft.is_symlink() {
                continue; // symlinks and junctions are not followed
            }
            if ft.is_dir() {
                ents.push(DirEnt::Dir(de.path().to_string_lossy().to_string()));
            } else if let Ok(md) = de.metadata() {
                ents.push(DirEnt::File { name: de.file_name(), len: md.len(), attrs: md.file_attributes() });
            }
        }

        let mut child_anc: Vec<usize> = anc.to_vec();
        if let Some(i) = entry {
            child_anc.push(i);
        }
        let child_explained = explained || entry.map(|i| !kb.entries[i].container).unwrap_or(false);
        let child_parent_ok = depth == 0 || entry.map(|i| kb.entries[i].container).unwrap_or(false);
        let dirs: Vec<&String> = ents.iter().filter_map(|e| if let DirEnt::Dir(p) = e { Some(p) } else { None }).collect();
        let results: Vec<(Sub, Option<Opened>)> = dirs
            .par_iter()
            .with_max_len(1)
            .map(|p| self.visit((*p).clone(), depth + 1, &child_anc, child_explained, child_parent_ok))
            .collect();

        // join everything back in directory order
        let (mut files, mut fcov, mut dsize, mut dcov, mut nfiles) = (0u64, 0u64, 0u64, 0u64, 0u64);
        let mut children: Vec<(String, u64, u64)> = vec![];
        let mut results = results.into_iter();
        let mut nf = 0u64;
        for e in ents {
            match e {
                DirEnt::File { name, len, attrs } => {
                    let full = || Path::new(&path).join(&name).to_string_lossy().to_string();
                    let (size, cloud) = counted_size(len, attrs, full);
                    sub.cloud += cloud;
                    files += size;
                    nfiles += 1;
                    nf += 1;
                    if let Some(i) = kb_file(kb, &npath, &name) {
                        fcov += size;
                        sub.items.push(Item::file(i, full(), size));
                    }
                }
                DirEnt::Dir(_) => {
                    let (csub, opened) = results.next().expect("one result per subfolder");
                    sub.append(csub);
                    if let Some(o) = opened {
                        dsize += o.size;
                        dcov += o.covered;
                        nfiles += o.nfiles;
                        if o.size >= RETAIN_CHILD {
                            children.push((o.name, o.size, o.size - o.covered));
                        }
                    }
                }
            }
        }
        sub.n_files += nf;
        self.files.fetch_add(nf, Relaxed);
        let size = files + dsize;
        let covered = finish_dir(kb, self.unknown_min, &path, depth, entry, explained, parent_ok, size, fcov + dcov, nfiles, &mut children, &mut sub.items);
        let name = path.trim_end_matches('\\').rsplit('\\').next().unwrap_or("").to_string();
        (sub, Some(Opened { size, covered, nfiles, name }))
    }
}

impl<'a> Scanner<'a> {
    /// The same scan as `run`, on `threads` threads. The result is identical, item for item.
    pub(crate) fn run_parallel(&mut self, root: &str, threads: usize) -> bool {
        let pool = match rayon::ThreadPoolBuilder::new()
            .num_threads(threads.max(1))
            // deep folder trees recurse; this is only reserved address space, not memory
            .stack_size(256 * MB as usize)
            .build()
        {
            Ok(p) => p,
            Err(_) => return self.run(root),
        };
        self.threads = threads.max(1);
        let ps = ParScan {
            kb: self.kb,
            unknown_min: self.unknown_min,
            progress: self.progress,
            dirs: Default::default(),
            files: Default::default(),
            last_tick: std::sync::Mutex::new(Instant::now()),
        };
        let (sub, opened) = pool.install(|| ps.visit(root.to_string(), 0, &[], false, false));
        if self.progress.is_some() {
            eprint!("\r{:<w$}\r", "", w = progress_width());
        }
        let Some(o) = opened else { return false };
        self.items = sub.items;
        self.inaccessible = sub.inaccessible;
        self.n_inacc = sub.n_inacc;
        self.n_dirs = sub.n_dirs;
        self.n_files = sub.n_files;
        self.cloud = sub.cloud;
        self.total = o.size;
        true
    }
}

/// Default number of scan threads for `root`.
pub(crate) fn default_threads(root: &str) -> usize {
    if has_seek_penalty(root) == Some(true) {
        return 1;
    }
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 8)
}
