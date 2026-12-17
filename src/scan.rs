//! Walking the disk: folders are listed in parallel, then added up in directory order.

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
    /// bytes of hard links met again after the first one (not counted twice)
    pub(crate) hardlinks: u64,
    /// threads used by the scan; the guesses later use the same number
    pub(crate) threads: usize,
}

/// One folder as listed by the first pass: what the second pass needs to add it up.
struct Node {
    path: String,
    depth: usize,
    entry: Option<usize>,
    /// one of the folders above is a non-container knowledge base entry
    explained: bool,
    /// the parent is the scan root or a container (unknown space may be reported here)
    parent_ok: bool,
    /// (file id or 0, size on disk) of every file; None: the folder could not be listed
    files: Option<Vec<(u64, u64)>>,
    /// knowledge base files here: (position in `files`, entry, full path)
    kb_files: Vec<(usize, usize, String)>,
    cloud: u64,
    children: Vec<Node>,
}

/// Totals of a folder, for its parent.
struct Opened {
    size: u64,
    covered: u64,
    nfiles: u64,
}

/// The first pass: lists folders in parallel (each folder is one task, its subfolders are
/// stolen by other threads). Everything a folder needs from above (knowledge base entries of
/// the folders it is inside, whether one of them already explains it) is passed down.
struct Lister<'a> {
    kb: &'a KnowledgeBase,
    progress: Option<&'a Lang>,
    dirs: std::sync::atomic::AtomicU64,
    files: std::sync::atomic::AtomicU64,
    last_tick: std::sync::Mutex<Instant>,
}

impl<'a> Lister<'a> {
    fn tick(&self, path: &str) {
        let Some(l) = self.progress else { return };
        let Ok(mut last) = self.last_tick.try_lock() else { return };
        if last.elapsed().as_millis() < 500 {
            return;
        }
        *last = Instant::now();
        use std::sync::atomic::Ordering::Relaxed;
        print_progress(l, self.dirs.load(Relaxed), self.files.load(Relaxed), path);
    }

    fn visit(&self, path: String, depth: usize, anc: &[usize], explained: bool, parent_ok: bool) -> Node {
        use rayon::prelude::*;
        use std::sync::atomic::Ordering::Relaxed;
        let kb = self.kb;
        let npath = norm(&path);
        let entry = if depth > 0 {
            let lname = npath.rsplit('\\').next().unwrap_or("").to_string();
            kb.match_dir(&npath, &lname, Path::new(&path), &|i| anc.contains(&i), explained)
        } else {
            None
        };
        let mut node = Node { path, depth, entry, explained, parent_ok, files: None, kb_files: vec![], cloud: 0, children: vec![] };
        let Some(ents) = list_entries(&node.path) else { return node };
        let n = self.dirs.fetch_add(1, Relaxed);
        if n.is_multiple_of(2000) {
            self.tick(&node.path);
        }
        let base = node.path.trim_end_matches('\\').to_string();
        let join = |name: &str| format!("{}\\{}", base, name);
        let mut files = Vec::with_capacity(ents.len());
        let mut dirs: Vec<String> = vec![];
        for e in ents {
            if e.is_link() {
                continue; // symlinks and junctions are not followed
            }
            if e.is_dir() {
                dirs.push(join(&e.name));
                continue;
            }
            let (size, cloud) = counted_size(e.len, e.alloc, e.attrs, || join(&e.name));
            node.cloud += cloud;
            if let Some(i) = kb_file(kb, &npath, &e.name) {
                node.kb_files.push((files.len(), i, join(&e.name)));
            }
            files.push((e.id, size));
        }
        self.files.fetch_add(files.len() as u64, Relaxed);
        node.files = Some(files);

        let mut child_anc: Vec<usize> = anc.to_vec();
        if let Some(i) = entry {
            child_anc.push(i);
        }
        let child_explained = explained || entry.map(|i| !kb.entries[i].container).unwrap_or(false);
        let child_parent_ok = depth == 0 || entry.map(|i| kb.entries[i].container).unwrap_or(false);
        node.children = dirs
            .into_par_iter()
            .with_max_len(1)
            .map(|p| self.visit(p, depth + 1, &child_anc, child_explained, child_parent_ok))
            .collect();
        node
    }
}

/// The entries of a folder: with file ids and sizes on disk where Windows gives them, otherwise
/// through std::fs (logical sizes, no ids). None when the folder cannot be listed.
fn list_entries(path: &str) -> Option<Vec<RawEnt>> {
    match list_dir(path) {
        Listing::Entries(v) => Some(v),
        Listing::Denied => None,
        Listing::Unsupported => {
            let rd = fs::read_dir(path).ok()?;
            let mut v = vec![];
            // map_while: an error ends the listing (retrying could loop forever on an unplugged drive)
            for de in rd.map_while(Result::ok) {
                let Ok(md) = de.metadata() else { continue };
                let tag = if md.file_type().is_symlink() { 0x2000_0000 } else { 0 };
                v.push(RawEnt { name: de.file_name().to_string_lossy().to_string(), attrs: md.file_attributes(), tag, len: md.len(), alloc: md.len(), id: 0 });
            }
            Some(v)
        }
    }
}

impl<'a> Scanner<'a> {
    pub(crate) fn new(kb: &'a KnowledgeBase, unknown_min: u64, progress: Option<&'a Lang>) -> Scanner<'a> {
        Scanner {
            kb,
            unknown_min: unknown_min.max(MIN_ITEM), // a 0 threshold would list empty folders
            progress,
            items: vec![], inaccessible: vec![], n_inacc: 0, n_dirs: 0, n_files: 0, cloud: 0, total: 0, hardlinks: 0, threads: 1,
        }
    }

    /// Scans `root` on `threads` threads. The folders are listed in parallel, then added up in
    /// one pass in directory order: a file with several hard links is counted at the first place
    /// it is met, so the result is the same whatever the number of threads.
    /// false when the root itself cannot be listed.
    pub(crate) fn run(&mut self, root: &str, threads: usize) -> bool {
        self.threads = threads.max(1);
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(self.threads)
            // deep folder trees recurse; this is only reserved address space, not memory
            .stack_size(256 * MB as usize)
            .build();
        let lister = Lister {
            kb: self.kb,
            progress: self.progress,
            dirs: Default::default(),
            files: Default::default(),
            last_tick: std::sync::Mutex::new(Instant::now()),
        };
        let show_progress = self.progress.is_some();
        let list = || {
            let tree = lister.visit(root.to_string(), 0, &[], false, false);
            if show_progress {
                eprintln!();
            }
            tree
        };
        let tree = match &pool {
            Ok(p) => p.install(list),
            Err(_) => list(),
        };
        if tree.files.is_none() {
            return false;
        }
        // hard links are recognized by the file id only where ids identify a file
        let mut seen = has_file_ids(root).then(HashSet::new);
        // adding up recurses as deep as the folders go: on a pool thread with a big stack
        let opened = match &pool {
            Ok(p) => p.install(|| self.add_up(tree, &mut seen)),
            Err(_) => self.add_up(tree, &mut seen),
        };
        match opened {
            Some(o) => {
                self.total = o.size;
                true
            }
            None => false,
        }
    }

    /// The second pass over one listed folder: sizes, hard links, report items.
    fn add_up(&mut self, n: Node, seen: &mut Option<HashSet<u64>>) -> Option<Opened> {
        let kb = self.kb;
        let Some(files) = n.files else {
            self.n_inacc += 1;
            if self.inaccessible.len() < 5000 {
                self.inaccessible.push(n.path.clone());
            }
            if let Some(i) = n.entry {
                if !kb.entries[i].container {
                    self.items.push(Item { kind: "kb", entry: Some(i), path: n.path, size: 0, total: 0, nfiles: 0, top: vec![], inaccessible: true, is_file: false });
                }
            }
            return None;
        };
        self.n_dirs += 1;
        self.n_files += files.len() as u64;
        self.cloud += n.cloud;
        let (mut fsize, mut fcov) = (0u64, 0u64);
        let mut kb_files = n.kb_files.into_iter().peekable();
        for (k, &(id, size)) in files.iter().enumerate() {
            let again = id != 0 && seen.as_mut().map(|s| !s.insert(id)).unwrap_or(false);
            let counted = if again {
                self.hardlinks += size;
                0
            } else {
                size
            };
            fsize += counted;
            if kb_files.peek().map(|f| f.0) == Some(k) {
                let (_, i, path) = kb_files.next().unwrap();
                fcov += counted;
                self.items.push(Item::file(i, path, counted));
            }
        }
        let mut nfiles = files.len() as u64;
        drop(files);
        let (mut dsize, mut dcov) = (0u64, 0u64);
        let mut children: Vec<(String, u64, u64)> = vec![];
        for c in n.children {
            let name = c.path.trim_end_matches('\\').rsplit('\\').next().unwrap_or("").to_string();
            if let Some(o) = self.add_up(c, seen) {
                dsize += o.size;
                dcov += o.covered;
                nfiles += o.nfiles;
                if o.size >= RETAIN_CHILD {
                    children.push((name, o.size, o.size - o.covered));
                }
            }
        }
        let size = fsize + dsize;
        let covered = finish_dir(kb, self.unknown_min, &n.path, n.depth, n.entry, n.explained, n.parent_ok, size, fcov + dcov, nfiles, &mut children, &mut self.items);
        Some(Opened { size, covered, nfiles })
    }
}

/// The size a file is counted with: the space it takes on disk, and its size if it is only in
/// the cloud (OneDrive and the like: counted as 0, it takes no space). Compressed files (NTFS
/// compression, CompactOS / WOF) and sparse ones (.vhdx…) are asked for their real size.
pub(crate) fn counted_size(len: u64, alloc: u64, attrs: u32, path: impl FnOnce() -> String) -> (u64, u64) {
    if attrs & FA_CLOUD != 0 {
        return (0, len);
    }
    // WOF keeps the compressed data aside: such a file is a reparse point listed with its full size
    if attrs & (FA_SPARSE | FA_COMPRESSED | FA_REPARSE_POINT) != 0 && len >= 8192 {
        if let Some(a) = allocated_size(&path()) {
            return (a, 0);
        }
    }
    (alloc, 0)
}

/// The knowledge base entry of a single file (the "files" field), when this one is listed.
pub(crate) fn kb_file(kb: &KnowledgeBase, dir_npath: &str, name: &str) -> Option<usize> {
    // %DRIVE%/pagefile.sys and the like: in the root of any drive
    if is_drive_root(dir_npath) {
        if let Some(&i) = kb.drive_files.get(&name.to_lowercase()) {
            return Some(i);
        }
    }
    if !kb.file_dirs.contains(dir_npath) {
        return None;
    }
    let key = format!("{}\\{}", dir_npath.trim_end_matches('\\'), name.to_lowercase());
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
    // one line per update, going down the window (a short log of where the scan is)
    eprintln!("{}", progress_line(&line, path, progress_width()).trim_end());
    let _ = std::io::stderr().flush();
}

/// Characters a progress line may take: one less than the console width, so it never wraps
/// and the lines going down the window stay one per update.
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

/// What a finished folder adds to the report.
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

/// Default number of scan threads for `root`.
pub(crate) fn default_threads(root: &str) -> usize {
    if has_seek_penalty(root) == Some(true) {
        return 1;
    }
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 8)
}
