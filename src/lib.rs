//! The sorting itself: look at a folder, work out where each kind of file belongs,
//! and move files there. Files are only ever moved, never deleted or overwritten.
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{fs, io};

pub mod config;

#[derive(Clone, Debug)]
pub struct FileItem {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    /// Lower case, without the dot.
    pub ext: String,
    pub modified: Option<SystemTime>,
}

/// Files whose names share a prefix ending in a job number, e.g. every
/// `Nurture 2372 ...` file. A job's files are finished with together.
#[derive(Clone, Debug)]
pub struct Batch {
    /// e.g. `Nurture 2372`
    pub key: String,
    /// The job number in the key, for sorting.
    pub number: Option<u64>,
    pub files: Vec<FileItem>,
    /// When any of its files last changed.
    pub newest: Option<SystemTime>,
}

impl Batch {
    /// How many files of each type, most first.
    pub fn type_counts(&self) -> Vec<(String, usize)> {
        let mut m: BTreeMap<&str, usize> = BTreeMap::new();
        for f in &self.files {
            *m.entry(f.ext.as_str()).or_default() += 1;
        }
        let mut v: Vec<_> = m.into_iter().map(|(e, n)| (e.to_string(), n)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v
    }
}

/// The words of a search: split on spaces, new lines, commas and semicolons, so a list
/// pasted from a spreadsheet column works.
fn terms(query: &str) -> impl Iterator<Item = String> + '_ {
    query.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|t| !t.is_empty()).map(str::to_lowercase)
}

/// `2300-2320` (either way round) as a range of job numbers.
fn range_of(term: &str) -> Option<(u64, u64)> {
    let (a, b) = term.split_once('-')?;
    let ok = |s: &str| s.len() >= 3 && s.bytes().all(|c| c.is_ascii_digit());
    if !ok(a) || !ok(b) {
        return None;
    }
    let (a, b) = (a.parse::<u64>().ok()?, b.parse::<u64>().ok()?);
    Some((a.min(b), a.max(b)))
}

fn term_matches(b: &Batch, t: &str) -> bool {
    if let Some((lo, hi)) = range_of(t) {
        return b.number.is_some_and(|n| (lo..=hi).contains(&n));
    }
    if t.bytes().all(|c| c.is_ascii_digit()) {
        if let Some(n) = b.number {
            // A whole number picks that job; a partly typed one, every job starting with it.
            return n.to_string().starts_with(t);
        }
    }
    b.key.to_lowercase().contains(t) || b.files.iter().any(|f| f.name.to_lowercase().contains(t))
}

/// Whether a job matches a search. Several words find jobs matching any of them:
/// `2300 2302 2307`, a range `2300-2320`, or text such as `FF`. An empty search matches all.
pub fn job_matches(b: &Batch, query: &str) -> bool {
    let mut any = false;
    for t in terms(query) {
        if term_matches(b, &t) {
            return true;
        }
        any = true;
    }
    !any
}

/// Job numbers in the search that no job has, so typos stand out.
pub fn numbers_not_found(batches: &[Batch], query: &str) -> Vec<String> {
    terms(query)
        .filter(|t| t.len() >= 3 && (t.bytes().all(|c| c.is_ascii_digit()) || range_of(t).is_some()))
        .filter(|t| !batches.iter().any(|b| term_matches(b, t)))
        .collect()
}

/// The job a file belongs to: its name up to and including the first number of three or
/// more digits (`Nurture 2372 FF Top Letters-1-250.bin` -> `Nurture 2372`). A name with no
/// such number is a job of its own.
pub fn batch_key(name: &str) -> (String, Option<u64>) {
    let stem = Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| name.to_string());
    let b = stem.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i - start >= 3 {
                let key = stem[..i].trim().to_string();
                return (key, stem[start..i].parse().ok());
            }
        } else {
            i += 1;
        }
    }
    (stem.trim().to_string(), None)
}

/// All the loose files of one type (extension) in the folder.
#[derive(Clone, Debug)]
pub struct Group {
    /// Lower case, without the dot. Empty for files with no extension.
    pub ext: String,
    pub files: Vec<FileItem>,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Scan {
    pub root: PathBuf,
    /// Most files first.
    pub groups: Vec<Group>,
    /// Jobs, lowest job number first.
    pub batches: Vec<Batch>,
    /// The folder's own sub folders, A to Z.
    pub subfolders: Vec<String>,
    /// For each type: the sub folders that already hold files of that type, and how many,
    /// most first. Looks two levels down, so `Lists\Step 1\*.xlsx` counts for `Lists`.
    pub homes: HashMap<String, Vec<(String, usize)>>,
}

impl Scan {
    /// The sub folder that already holds the most files of this type.
    pub fn learned_home(&self, ext: &str) -> Option<(&str, usize)> {
        self.homes.get(ext).and_then(|v| v.first()).map(|(s, n)| (s.as_str(), *n))
    }
}

pub fn ext_of(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Files that belong where they are: Office lock files and Windows/Mac folder metadata.
fn ignored(name: &str) -> bool {
    let l = name.to_lowercase();
    l.starts_with("~$") || matches!(l.as_str(), "desktop.ini" | "thumbs.db" | ".ds_store" | "icon\r")
}

/// Looks at the loose files directly inside `root` (not inside its sub folders).
pub fn scan(root: &Path) -> io::Result<Scan> {
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    let mut subfolders = Vec::new();
    for entry in fs::read_dir(root)? {
        let Ok(entry) = entry else { continue };
        let Ok(ft) = entry.file_type() else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        if ft.is_dir() {
            subfolders.push(name);
        } else if ft.is_file() && !ignored(&name) {
            let meta = entry.metadata().ok();
            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified = meta.and_then(|m| m.modified().ok());
            let ext = ext_of(&name);
            let g = groups.entry(ext.clone()).or_insert_with(|| Group { ext: ext.clone(), files: Vec::new(), bytes: 0 });
            g.bytes += size;
            g.files.push(FileItem { path: entry.path(), name, size, ext, modified });
        }
    }
    subfolders.sort_by_key(|s| s.to_lowercase());

    let mut homes: HashMap<String, Vec<(String, usize)>> = HashMap::new();
    for sub in &subfolders {
        let mut counts = HashMap::new();
        tally(&root.join(sub), 2, &mut counts);
        for (ext, n) in counts {
            homes.entry(ext).or_default().push((sub.clone(), n));
        }
    }
    for v in homes.values_mut() {
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    }

    let mut groups: Vec<Group> = groups.into_values().collect();
    for g in &mut groups {
        g.files.sort_by_key(|f| f.name.to_lowercase());
    }
    groups.sort_by(|a, b| b.files.len().cmp(&a.files.len()).then_with(|| a.ext.cmp(&b.ext)));
    let batches = batches_of(&groups);
    Ok(Scan { root: root.to_path_buf(), groups, batches, subfolders, homes })
}

fn batches_of(groups: &[Group]) -> Vec<Batch> {
    let mut m: HashMap<String, Batch> = HashMap::new();
    for f in groups.iter().flat_map(|g| &g.files) {
        let (key, number) = batch_key(&f.name);
        let b = m.entry(key.to_lowercase()).or_insert_with(|| Batch { key, number, files: Vec::new(), newest: None });
        b.newest = b.newest.max(f.modified);
        b.files.push(f.clone());
    }
    let mut v: Vec<Batch> = m.into_values().collect();
    for b in &mut v {
        b.files.sort_by_key(|f| f.name.to_lowercase());
    }
    // Numbered jobs in number order, then the rest A to Z.
    v.sort_by(|a, b| {
        (a.number.is_none(), a.number, a.key.to_lowercase()).cmp(&(b.number.is_none(), b.number, b.key.to_lowercase()))
    });
    v
}

fn tally(dir: &Path, depth: u32, counts: &mut HashMap<String, usize>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_file() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !ignored(&name) {
                *counts.entry(ext_of(&name)).or_default() += 1;
            }
        } else if ft.is_dir() && depth > 1 {
            tally(&entry.path(), depth - 1, counts);
        }
    }
}

/// Why a sub folder name cannot be used, if it cannot.
pub fn folder_name_problem(name: &str) -> Option<&'static str> {
    let t = name.trim();
    if t.is_empty() {
        return Some("Type a folder name");
    }
    if t == "." || t == ".." {
        return Some("That is not a folder name");
    }
    if t.chars().any(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control()) {
        return Some("Folder names cannot contain < > : \" / \\ | ? *");
    }
    if t.ends_with('.') {
        return Some("Folder names cannot end with a dot");
    }
    None
}

#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// `name.ext`, then `name (2).ext`, `name (3).ext`, ...
fn candidate(dir: &Path, file_name: &str, n: u32) -> PathBuf {
    if n == 1 {
        return dir.join(file_name);
    }
    let p = Path::new(file_name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    match p.extension() {
        Some(e) => dir.join(format!("{stem} ({n}).{}", e.to_string_lossy())),
        None => dir.join(format!("{stem} ({n})")),
    }
}

/// Moves `src` into `dir` (made if missing). If a file of that name is already there, the
/// moved file gets ` (2)` etc. added to its name: an existing file is never replaced.
pub fn move_into(src: &Path, dir: &Path) -> io::Result<PathBuf> {
    let name = src
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a file"))?
        .to_string_lossy()
        .into_owned();
    fs::create_dir_all(dir)?;
    for n in 1..10_000 {
        let dest = candidate(dir, &name, n);
        if dest.exists() {
            continue;
        }
        match move_no_replace(src, &dest) {
            Ok(()) => return Ok(dest),
            // Someone else put a file there between the check and the move: try the next name.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("too many files with this name already"))
}

/// One file move that fails, rather than replaces, if the destination exists.
#[cfg(windows)]
fn move_no_replace(src: &Path, dest: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_COPY_ALLOWED, MOVEFILE_WRITE_THROUGH};
    let wide = |p: &Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let (s, d) = (wide(src), wide(dest));
    // No MOVEFILE_REPLACE_EXISTING: Windows refuses rather than overwrite.
    let ok = unsafe { MoveFileExW(s.as_ptr(), d.as_ptr(), MOVEFILE_COPY_ALLOWED | MOVEFILE_WRITE_THROUGH) };
    if ok != 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    match e.raw_os_error() {
        Some(80) | Some(183) => Err(io::Error::new(io::ErrorKind::AlreadyExists, e)),
        _ => Err(e),
    }
}

#[cfg(not(windows))]
fn move_no_replace(src: &Path, dest: &Path) -> io::Result<()> {
    if dest.exists() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(src, dest)
}

/// Puts moved files back where they were, newest first. Returns what went back and what could not.
pub fn undo(moves: &[Moved]) -> (Vec<Moved>, Vec<(PathBuf, String)>) {
    let mut back = Vec::new();
    let mut failed = Vec::new();
    for m in moves.iter().rev() {
        let dir = m.from.parent().unwrap_or(Path::new("."));
        // Back under its old name if that is free, otherwise as "name (2)".
        let res = (|| {
            let name = m.from.file_name().unwrap_or_default();
            let mut n = 1;
            loop {
                let dest = candidate(dir, &name.to_string_lossy(), n);
                if !dest.exists() {
                    match move_no_replace(&m.to, &dest) {
                        Ok(()) => return Ok(dest),
                        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                        Err(e) => return Err(e),
                    }
                }
                n += 1;
                if n > 10_000 {
                    return Err(io::Error::other("too many files with this name"));
                }
            }
        })();
        match res {
            Ok(to) => back.push(Moved { from: m.to.clone(), to }),
            Err(e) => failed.push((m.to.clone(), e.to_string())),
        }
    }
    (back, failed)
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} bytes")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}
