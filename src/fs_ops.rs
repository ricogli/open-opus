use crate::models::{
    AppConfig, BatchCaseMode, BatchRenameRule, DuplicateGroup, FileEntry, OpEvent, PreviewData,
    PreviewKind, SearchHit, SortColumn, SortOrder, SyncDiffItem, SyncStatus,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct OpControl {
    pub paused: Arc<AtomicBool>,
    pub cancelled: Arc<AtomicBool>,
}

impl OpControl {
    pub fn new() -> Self {
        Self {
            paused: Arc::new(AtomicBool::new(false)),
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn wait_if_paused(&self) -> bool {
        while self.paused.load(Ordering::Relaxed) {
            if self.cancelled.load(Ordering::Relaxed) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
        self.cancelled.load(Ordering::Relaxed)
    }
}
use chrono::{DateTime, Local};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use walkdir::WalkDir;

#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

pub fn list_drives() -> Vec<PathBuf> {
    let mut drives = Vec::new();
    #[cfg(windows)]
    {
        for letter in b'A'..=b'Z' {
            let p = PathBuf::from(format!("{}:\\", letter as char));
            if p.exists() {
                drives.push(p);
            }
        }
    }
    #[cfg(not(windows))]
    {
        drives.push(PathBuf::from("/"));
    }
    drives
}

pub fn config_file_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("open-opus").join("config.json")
}

pub fn load_config() -> AppConfig {
    let p = config_file_path();
    if let Ok(data) = fs::read_to_string(&p) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&data) {
            if cfg.config_version < 2 {
                cfg.config_version = 2;
                cfg.show_tree = false;
                cfg.show_preview = false;
                cfg.dual_pane = true;
                save_config(&cfg);
            }
            return cfg;
        }
    }
    AppConfig::default()
}

pub fn save_config(cfg: &AppConfig) {
    let p = config_file_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(data) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(p, data);
    }
}

pub fn read_directory_expanded(
    dir: &Path,
    expanded: &HashSet<PathBuf>,
    show_hidden: bool,
    sort_col: SortColumn,
    sort_order: SortOrder,
) -> Result<Vec<FileEntry>, String> {
    let mut out = Vec::new();
    collect_expanded_level(dir, dir, expanded, show_hidden, sort_col, sort_order, 0, &mut out)?;
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn collect_expanded_level(
    base_dir: &Path,
    dir: &Path,
    expanded: &HashSet<PathBuf>,
    show_hidden: bool,
    sort_col: SortColumn,
    sort_order: SortOrder,
    depth: usize,
    out: &mut Vec<FileEntry>,
) -> Result<(), String> {
    if depth > 6 {
        return Ok(());
    }
    let mut entries = read_directory(dir)?;
    entries.retain(|e| show_hidden || !e.is_hidden);
    entries.sort_by(|ea, eb| {
        match (ea.is_dir, eb.is_dir) {
            (true, false) => return std::cmp::Ordering::Less,
            (false, true) => return std::cmp::Ordering::Greater,
            _ => {}
        }
        let ord = match sort_col {
            SortColumn::Name => ea.name.to_lowercase().cmp(&eb.name.to_lowercase()),
            SortColumn::Ext => ea
                .ext
                .to_lowercase()
                .cmp(&eb.ext.to_lowercase())
                .then_with(|| ea.name.to_lowercase().cmp(&eb.name.to_lowercase())),
            SortColumn::Size => ea.size.cmp(&eb.size),
            SortColumn::Modified => ea.modified.cmp(&eb.modified),
        };
        match sort_order {
            SortOrder::Asc => ord,
            SortOrder::Desc => ord.reverse(),
        }
    });

    for mut e in entries {
        e.depth = depth;
        e.rel_path = e
            .path
            .strip_prefix(base_dir)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| e.name.clone());
        let is_dir = e.is_dir;
        let path = e.path.clone();
        out.push(e);
        if is_dir && expanded.contains(&path) {
            let _ = collect_expanded_level(
                base_dir,
                &path,
                expanded,
                show_hidden,
                sort_col,
                sort_order,
                depth + 1,
                out,
            );
        }
    }
    Ok(())
}

pub fn read_collection_entries(paths: &[PathBuf]) -> Vec<FileEntry> {
    paths
        .iter()
        .filter(|p| p.exists())
        .filter_map(|p| entry_from_path(p, p.parent().unwrap_or(p)))
        .collect()
}

pub fn find_duplicates(root: &Path, min_size: u64) -> Vec<DuplicateGroup> {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for entry in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            let len = meta.len();
            if len >= min_size {
                by_size.entry(len).or_default().push(entry.into_path());
            }
        }
    }

    let mut groups = Vec::new();
    for (size, files) in by_size {
        if files.len() < 2 {
            continue;
        }
        let mut by_hash: HashMap<u64, Vec<PathBuf>> = HashMap::new();
        for f in files {
            if let Ok(h) = fnv1a_file_hash(&f) {
                by_hash.entry(h).or_default().push(f);
            }
        }
        for (hash, mut bucket) in by_hash {
            if bucket.len() < 2 {
                continue;
            }
            bucket.sort();
            // Stage 3: Exact byte-for-byte verification so 64-bit hash collisions can NEVER cause false duplicate deletion
            let mut verified_clusters: Vec<Vec<PathBuf>> = Vec::new();
            for candidate in bucket {
                let mut placed = false;
                for cluster in &mut verified_clusters {
                    if files_are_identical(&cluster[0], &candidate).unwrap_or(false) {
                        cluster.push(candidate.clone());
                        placed = true;
                        break;
                    }
                }
                if !placed {
                    verified_clusters.push(vec![candidate]);
                }
            }
            for cluster in verified_clusters {
                if cluster.len() >= 2 {
                    groups.push(DuplicateGroup {
                        size,
                        hash,
                        files: cluster,
                    });
                }
            }
        }
    }
    groups.sort_by(|a, b| (b.size * b.files.len() as u64).cmp(&(a.size * a.files.len() as u64)));
    groups
}

fn files_are_identical(a: &Path, b: &Path) -> std::io::Result<bool> {
    let mut fa = fs::File::open(a)?;
    let mut fb = fs::File::open(b)?;
    let mut ba = [0u8; 16384];
    let mut bb = [0u8; 16384];
    loop {
        let na = fa.read(&mut ba)?;
        let nb = fb.read(&mut bb)?;
        if na != nb {
            return Ok(false);
        }
        if na == 0 {
            return Ok(true);
        }
        if ba[..na] != bb[..nb] {
            return Ok(false);
        }
    }
}

fn fnv1a_file_hash(path: &Path) -> std::io::Result<u64> {
    let mut f = fs::File::open(path)?;
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut buf = [0u8; 16384];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    Ok(hash)
}

/// Instant search: uses Voidtools Everything CLI (`es.exe`) when installed, otherwise falls back to fast Rust WalkDir.
pub fn search_files(query: &str, scope: &Path, max_results: usize) -> (Vec<SearchHit>, bool) {
    let q = query.trim();
    if q.is_empty() {
        return (Vec::new(), false);
    }
    // Try Everything CLI (`es.exe`) first for instant system-wide/scoped search
    if let Ok(out) = std::process::Command::new("es.exe")
        .args([
            "-n",
            &max_results.to_string(),
            "-path",
            &scope.to_string_lossy(),
            q,
        ])
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut hits = Vec::new();
            for line in text.lines() {
                let p = PathBuf::from(line.trim());
                if p.as_os_str().is_empty() {
                    continue;
                }
                let meta = fs::metadata(&p).ok();
                let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                let size = meta.as_ref().map(|m| if is_dir { 0 } else { m.len() }).unwrap_or(0);
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| p.to_string_lossy().to_string());
                hits.push(SearchHit {
                    path: p,
                    name,
                    is_dir,
                    size,
                });
            }
            return (hits, true);
        }
    }

    // Fallback: fast Rust WalkDir search inside scope
    let q_low = q.to_lowercase();
    let mut hits = Vec::new();
    for entry in WalkDir::new(scope)
        .min_depth(1)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.to_lowercase().contains(&q_low) {
            let is_dir = entry.file_type().is_dir();
            let size = if is_dir {
                0
            } else {
                entry.metadata().map(|m| m.len()).unwrap_or(0)
            };
            hits.push(SearchHit {
                path: entry.into_path(),
                name,
                is_dir,
                size,
            });
            if hits.len() >= max_results {
                break;
            }
        }
    }
    (hits, false)
}

pub fn compute_ext_breakdown(entries: &[FileEntry]) -> Vec<(String, usize, u64)> {
    let mut map: HashMap<String, (usize, u64)> = HashMap::new();
    for e in entries {
        if e.is_dir {
            continue;
        }
        let key = if e.ext.is_empty() {
            "(无扩展名)".to_string()
        } else {
            e.ext.to_uppercase()
        };
        let slot = map.entry(key).or_insert((0, 0));
        slot.0 += 1;
        slot.1 += e.size;
    }
    let mut list: Vec<(String, usize, u64)> = map.into_iter().map(|(k, (c, s))| (k, c, s)).collect();
    list.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.1.cmp(&a.1)));
    list
}

pub fn read_directory(dir: &Path) -> Result<Vec<FileEntry>, String> {
    let read_dir = fs::read_dir(dir).map_err(|e| format!("无法读取目录: {}", e))?;
    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let path = item.path();
        if let Some(entry) = entry_from_path(&path, dir) {
            entries.push(entry);
        }
    }
    Ok(entries)
}

pub fn read_directory_flat(dir: &Path, max_items: usize) -> Result<Vec<FileEntry>, String> {
    let mut entries = Vec::new();
    for entry in WalkDir::new(dir)
        .min_depth(1)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if path.is_file() {
            if let Some(fe) = entry_from_path(path, dir) {
                entries.push(fe);
                if entries.len() >= max_items {
                    break;
                }
            }
        }
    }
    Ok(entries)
}

pub fn list_subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort_by(|a, b| {
        a.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
            .cmp(
                &b.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            )
    });
    dirs
}

fn entry_from_path(path: &Path, base_dir: &Path) -> Option<FileEntry> {
    let meta = fs::symlink_metadata(path).ok()?;
    let is_dir = meta.is_dir();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());
    let rel_path = path
        .strip_prefix(base_dir)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| name.clone());
    let ext = if is_dir {
        String::new()
    } else {
        path.extension()
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_default()
    };

    let modified = meta.modified().ok().map(DateTime::<Local>::from);
    let created = meta.created().ok().map(DateTime::<Local>::from);
    let readonly = meta.permissions().readonly();
    let size = if is_dir { 0 } else { meta.len() };

    let is_hidden = is_hidden_file(&name, &meta);

    Some(FileEntry {
        path: path.to_path_buf(),
        name,
        rel_path,
        ext,
        is_dir,
        is_hidden,
        size,
        folder_size_computed: !is_dir,
        modified,
        created,
        readonly,
        depth: 0,
    })
}

#[cfg(windows)]
fn is_hidden_file(name: &str, meta: &fs::Metadata) -> bool {
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    let attrs = meta.file_attributes();
    (attrs & FILE_ATTRIBUTE_HIDDEN != 0)
        || (attrs & FILE_ATTRIBUTE_SYSTEM != 0)
        || name.starts_with('.')
}

#[cfg(not(windows))]
fn is_hidden_file(name: &str, _meta: &fs::Metadata) -> bool {
    name.starts_with('.')
}

/// Builds clickable breadcrumb segments from a path, keeping Windows paths strictly absolute (e.g. C:\Users, never C:Users).
pub fn build_breadcrumb_segments(path: &Path) -> Vec<(String, PathBuf)> {
    let mut acc = PathBuf::new();
    path.components()
        .filter_map(|c| {
            let s = c.as_os_str().to_string_lossy().to_string();
            acc.push(c.as_os_str());
            if s == "\\" || s == "/" {
                return None;
            }
            if s.len() == 2 && s.ends_with(':') {
                let mut drive_root = PathBuf::from(format!("{}\\", s));
                if drive_root.as_os_str().is_empty() {
                    drive_root = acc.clone();
                }
                return Some((s, drive_root));
            }
            Some((s, acc.clone()))
        })
        .collect()
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{} bytes", bytes)
    } else if b < MB {
        let kb = b / KB;
        if kb >= 100.0 {
            format!("{:.0} KB", kb)
        } else {
            format!("{:.2} KB", kb)
        }
    } else if b < GB {
        format!("{:.2} MB", b / MB)
    } else if b < TB {
        format!("{:.2} GB", b / GB)
    } else {
        format!("{:.2} TB", b / TB)
    }
}

pub fn format_relative_date(dt: &DateTime<Local>) -> String {
    let now = Local::now();
    let today = now.date_naive();
    let d = dt.date_naive();
    let days = (today - d).num_days();
    if days == 0 {
        "Today".to_string()
    } else if days == 1 {
        "Yesterday".to_string()
    } else if (2..=6).contains(&days) {
        dt.format("%A").to_string()
    } else {
        dt.format("%y/%m/%d").to_string()
    }
}

pub fn is_modified_within_30_days(dt: Option<&DateTime<Local>>) -> bool {
    let Some(t) = dt else { return false };
    let diff = Local::now().signed_duration_since(*t);
    diff.num_days() <= 30 && diff.num_seconds() >= 0
}

pub fn calc_folder_size(path: &Path) -> u64 {
    WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

pub fn is_ancestor_path(src: &Path, dst: &Path) -> bool {
    let norm_src = fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
    // dst might not exist yet, so canonicalize its deepest existing ancestor + append remainder
    let mut cur = dst.to_path_buf();
    let mut tail = Vec::new();
    while !cur.exists() {
        if let Some(name) = cur.file_name() {
            tail.push(name.to_os_string());
        }
        let Some(parent) = cur.parent() else { break };
        cur = parent.to_path_buf();
    }
    let mut norm_dst = fs::canonicalize(&cur).unwrap_or(cur);
    for seg in tail.into_iter().rev() {
        norm_dst.push(seg);
    }
    norm_dst == norm_src || norm_dst.starts_with(&norm_src)
}

pub fn copy_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    if src.is_dir() {
        if is_ancestor_path(src, dst) {
            return Err(format!(
                "无法将目录复制到其自身或子目录中: {} -> {}",
                src.display(),
                dst.display()
            ));
        }
        fs::create_dir_all(dst).map_err(|e| format!("创建目录失败 {}: {}", dst.display(), e))?;
        for entry in fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
            let child_src = entry.path();
            let child_dst = dst.join(entry.file_name());
            copy_recursive(&child_src, &child_dst)?;
        }
        Ok(())
    } else {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::copy(src, dst)
            .map(|_| ())
            .map_err(|e| format!("复制失败 {} -> {}: {}", src.display(), dst.display(), e))
    }
}

pub fn move_item(src: &Path, dst: &Path) -> Result<(), String> {
    if fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    // Cross-volume fallback: copy then remove
    copy_recursive(src, dst)?;
    if src.is_dir() {
        fs::remove_dir_all(src).map_err(|e| format!("删除源目录失败 {}: {}", src.display(), e))
    } else {
        fs::remove_file(src).map_err(|e| format!("删除源文件失败 {}: {}", src.display(), e))
    }
}

pub fn unique_target_path(dst_dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dst_dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let p = Path::new(file_name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| file_name.to_string());
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for i in 1..1000 {
        let next = dst_dir.join(format!("{} ({}){}", stem, i, ext));
        if !next.exists() {
            return next;
        }
    }
    candidate
}

pub fn spawn_copy_or_move(
    items: Vec<PathBuf>,
    dest_dir: PathBuf,
    is_move: bool,
    tx: Sender<OpEvent>,
    ctrl: OpControl,
) {
    std::thread::spawn(move || {
        let total = items.len();
        let label = if is_move { "移动" } else { "复制" }.to_string();
        let mut ok_count = 0usize;
        let mut last_err: Option<String> = None;

        for (idx, src) in items.iter().enumerate() {
            if ctrl.wait_if_paused() {
                let _ = tx.send(OpEvent::Done {
                    summary: format!("{}已取消 ({}/{})", label, ok_count, total),
                    refresh_left: true,
                    refresh_right: true,
                    error: None,
                });
                return;
            }
            let name = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let _ = tx.send(OpEvent::Progress {
                label: label.clone(),
                current: idx + 1,
                total,
                current_file: name.clone(),
            });

            let dst = if dest_dir.join(&name) == *src {
                unique_target_path(&dest_dir, &name)
            } else {
                dest_dir.join(&name)
            };

            let res = if is_move {
                move_item(src, &dst)
            } else {
                copy_recursive(src, &dst)
            };

            match res {
                Ok(_) => ok_count += 1,
                Err(e) => last_err = Some(e),
            }
        }

        let _ = tx.send(OpEvent::Done {
            summary: format!("{}完成: {}/{}", label, ok_count, total),
            refresh_left: true,
            refresh_right: true,
            error: last_err,
        });
    });
}

pub fn spawn_delete(items: Vec<PathBuf>, use_recycle_bin: bool, tx: Sender<OpEvent>, ctrl: OpControl) {
    std::thread::spawn(move || {
        let total = items.len();
        let mut ok_count = 0usize;
        let mut last_err: Option<String> = None;

        for (idx, path) in items.iter().enumerate() {
            if ctrl.wait_if_paused() {
                let _ = tx.send(OpEvent::Done {
                    summary: format!("删除已取消 ({}/{})", ok_count, total),
                    refresh_left: true,
                    refresh_right: true,
                    error: None,
                });
                return;
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let _ = tx.send(OpEvent::Progress {
                label: if use_recycle_bin {
                    "移至回收站".into()
                } else {
                    "永久删除".into()
                },
                current: idx + 1,
                total,
                current_file: name,
            });

            let res = if use_recycle_bin {
                trash::delete(path).map_err(|e| format!("回收站删除失败: {}", e))
            } else if path.is_dir() {
                fs::remove_dir_all(path).map_err(|e| format!("删除目录失败: {}", e))
            } else {
                fs::remove_file(path).map_err(|e| format!("删除文件失败: {}", e))
            };

            match res {
                Ok(_) => ok_count += 1,
                Err(e) => last_err = Some(e),
            }
        }

        let _ = tx.send(OpEvent::Done {
            summary: format!("删除完成: {}/{}", ok_count, total),
            refresh_left: true,
            refresh_right: true,
            error: last_err,
        });
    });
}

pub fn compute_batch_new_name(entry: &FileEntry, idx: usize, rule: &BatchRenameRule) -> String {
    let (mut stem, mut ext) = if entry.is_dir {
        (entry.name.clone(), String::new())
    } else {
        let p = Path::new(&entry.name);
        let s = p
            .file_stem()
            .map(|x| x.to_string_lossy().to_string())
            .unwrap_or_else(|| entry.name.clone());
        let e = p
            .extension()
            .map(|x| x.to_string_lossy().to_string())
            .unwrap_or_default();
        (s, e)
    };

    if !rule.find.is_empty() {
        if rule.use_regex {
            stem = simple_regex_replace(&stem, &rule.find, &rule.replace, rule.case_insensitive);
            if rule.apply_to_ext && !ext.is_empty() {
                ext = simple_regex_replace(&ext, &rule.find, &rule.replace, rule.case_insensitive);
            }
        } else {
            stem = stem.replace(&rule.find, &rule.replace);
            if rule.apply_to_ext && !ext.is_empty() {
                ext = ext.replace(&rule.find, &rule.replace);
            }
        }
    }

    stem = format!("{}{}{}", rule.prefix, stem, rule.suffix);

    if rule.use_numbering {
        let num = rule.num_start + idx;
        let width = rule.num_padding.max(1);
        stem = format!("{}_{:0width$}", stem, num, width = width);
    }

    stem = apply_case(&stem, rule.case_mode);
    if rule.apply_to_ext && !ext.is_empty() {
        ext = apply_case(&ext, rule.case_mode);
    }

    if ext.is_empty() {
        stem
    } else {
        format!("{}.{}", stem, ext)
    }
}

/// Zero-dependency regex-style replace supporting ^, $, ., *, +, ?, \d, \w, \s, [...], (...), and $1..$9 backrefs.
pub fn simple_regex_replace(input: &str, pattern: &str, replacement: &str, case_insensitive: bool) -> String {
    let chars: Vec<char> = input.chars().collect();
    let pat_chars: Vec<char> = pattern.chars().collect();
    let anchored_start = pat_chars.first() == Some(&'^');
    let pat_slice = if anchored_start { &pat_chars[1..] } else { &pat_chars[..] };

    let mut out = String::with_capacity(input.len() + replacement.len());
    let mut pos = 0usize;
    let mut matched_any = false;

    while pos <= chars.len() {
        if anchored_start && pos > 0 {
            break;
        }
        let mut caps: Vec<String> = Vec::new();
        if let Some(end) = rx_match_here(&chars, pos, pat_slice, 0, &mut caps, case_insensitive) {
            matched_any = true;
            // Expand $1..$9 backreferences
            let mut rchars = replacement.chars().peekable();
            while let Some(rc) = rchars.next() {
                if rc == '$' {
                    if let Some(&d) = rchars.peek() {
                        if let Some(idx) = d.to_digit(10) {
                            rchars.next();
                            if idx == 0 {
                                for c in &chars[pos..end] {
                                    out.push(*c);
                                }
                            } else if let Some(cap) = caps.get((idx - 1) as usize) {
                                out.push_str(cap);
                            }
                            continue;
                        }
                    }
                }
                out.push(rc);
            }
            if end == pos {
                if pos < chars.len() {
                    out.push(chars[pos]);
                }
                pos += 1;
            } else {
                pos = end;
            }
            if anchored_start {
                for c in &chars[pos..] {
                    out.push(*c);
                }
                break;
            }
        } else {
            if pos < chars.len() {
                out.push(chars[pos]);
            }
            pos += 1;
        }
    }

    if matched_any {
        out
    } else {
        input.to_string()
    }
}

fn rx_char_eq(a: char, b: char, ci: bool) -> bool {
    if ci {
        a.to_lowercase().eq(b.to_lowercase())
    } else {
        a == b
    }
}

fn rx_atom_matches(ch: char, pat: &[char], pi: usize, ci: bool) -> Option<usize> {
    if pi >= pat.len() {
        return None;
    }
    match pat[pi] {
        '.' => Some(pi + 1),
        '\\' if pi + 1 < pat.len() => {
            let ok = match pat[pi + 1] {
                'd' => ch.is_ascii_digit(),
                'w' => ch.is_alphanumeric() || ch == '_',
                's' => ch.is_whitespace(),
                other => rx_char_eq(ch, other, ci),
            };
            if ok { Some(pi + 2) } else { None }
        }
        '[' => {
            let mut j = pi + 1;
            let negate = j < pat.len() && pat[j] == '^';
            if negate {
                j += 1;
            }
            let mut hit = false;
            while j < pat.len() && pat[j] != ']' {
                if j + 2 < pat.len() && pat[j + 1] == '-' && pat[j + 2] != ']' {
                    let lo = pat[j];
                    let hi = pat[j + 2];
                    if (lo..=hi).contains(&ch) || (ci && ((lo.to_ascii_lowercase()..=hi.to_ascii_lowercase()).contains(&ch.to_ascii_lowercase()))) {
                        hit = true;
                    }
                    j += 3;
                } else {
                    if rx_char_eq(ch, pat[j], ci) {
                        hit = true;
                    }
                    j += 1;
                }
            }
            if j < pat.len() && pat[j] == ']' && (hit != negate) {
                Some(j + 1)
            } else {
                None
            }
        }
        lit => {
            if rx_char_eq(ch, lit, ci) {
                Some(pi + 1)
            } else {
                None
            }
        }
    }
}

fn rx_atom_len(pat: &[char], pi: usize) -> usize {
    if pi >= pat.len() {
        return 0;
    }
    match pat[pi] {
        '\\' if pi + 1 < pat.len() => 2,
        '[' => {
            let mut j = pi + 1;
            while j < pat.len() && pat[j] != ']' {
                j += 1;
            }
            (j + 1 - pi).min(pat.len() - pi)
        }
        _ => 1,
    }
}

fn rx_match_here(
    s: &[char],
    si: usize,
    pat: &[char],
    pi: usize,
    caps: &mut Vec<String>,
    ci: bool,
) -> Option<usize> {
    if pi >= pat.len() {
        return Some(si);
    }
    if pat[pi] == '$' && pi + 1 == pat.len() {
        return if si == s.len() { Some(si) } else { None };
    }
    // Capture group (...)
    if pat[pi] == '(' {
        let mut depth = 1usize;
        let mut j = pi + 1;
        while j < pat.len() && depth > 0 {
            if pat[j] == '(' && (j == 0 || pat[j - 1] != '\\') {
                depth += 1;
            } else if pat[j] == ')' && (j == 0 || pat[j - 1] != '\\') {
                depth -= 1;
            }
            if depth > 0 {
                j += 1;
            }
        }
        if j < pat.len() && pat[j] == ')' {
            let inner = &pat[pi + 1..j];
            let after = j + 1;
            let cap_idx = caps.len();
            caps.push(String::new());
            // Try longest inner match first by stepping end back
            let mut end_try = s.len();
            loop {
                let mut inner_caps = Vec::new();
                if let Some(m_end) = rx_match_here(&s[..end_try], si, inner, 0, &mut inner_caps, ci) {
                    if m_end == end_try {
                        caps[cap_idx] = s[si..m_end].iter().collect();
                        if let Some(final_end) = rx_match_here(s, m_end, pat, after, caps, ci) {
                            return Some(final_end);
                        }
                    }
                }
                if end_try == si {
                    break;
                }
                end_try -= 1;
            }
            caps.pop();
            return None;
        }
    }

    let alen = rx_atom_len(pat, pi);
    let q_idx = pi + alen;
    let quant = pat.get(q_idx).copied();

    if matches!(quant, Some('*') | Some('+') | Some('?')) {
        let next_pi = q_idx + 1;
        let min_rep = if quant == Some('+') { 1 } else { 0 };
        let max_rep = if quant == Some('?') { 1 } else { s.len() - si };
        let mut count = 0usize;
        while count < max_rep && si + count < s.len() && rx_atom_matches(s[si + count], pat, pi, ci).is_some() {
            count += 1;
        }
        while count >= min_rep {
            if let Some(end) = rx_match_here(s, si + count, pat, next_pi, caps, ci) {
                return Some(end);
            }
            if count == 0 {
                break;
            }
            count -= 1;
        }
        None
    } else if si < s.len() {
        let next_pi = rx_atom_matches(s[si], pat, pi, ci)?;
        rx_match_here(s, si + 1, pat, next_pi, caps, ci)
    } else {
        None
    }
}

/// Reads entries inside a ZIP archive via Windows built-in .NET ZipFile (zero extra crates).
pub fn read_zip_entries(zip_path: &Path) -> Result<Vec<FileEntry>, String> {
    let escaped = zip_path.display().to_string().replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName System.IO.Compression.FileSystem; $z = [System.IO.Compression.ZipFile]::OpenRead('{}'); foreach ($e in $z.Entries) {{ Write-Output (\"{{0}}|{{1}}|{{2}}\" -f $e.FullName, $e.Length, $e.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss')) }}; $z.Dispose()",
        escaped
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .map_err(|e| format!("无法读取 ZIP: {}", e))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut entries = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.splitn(3, '|').collect();
        if parts.len() < 3 {
            continue;
        }
        let full = parts[0].trim();
        if full.is_empty() {
            continue;
        }
        let is_dir = full.ends_with('/') || full.ends_with('\\');
        let size = parts[1].trim().parse::<u64>().unwrap_or(0);
        let modified = chrono::NaiveDateTime::parse_from_str(parts[2].trim(), "%Y-%m-%d %H:%M:%S")
            .ok()
            .and_then(|ndt| ndt.and_local_timezone(Local).single());
        let name = full.trim_end_matches(['/', '\\']).to_string();
        let ext = if is_dir {
            String::new()
        } else {
            Path::new(&name)
                .extension()
                .map(|e| e.to_string_lossy().to_string())
                .unwrap_or_default()
        };
        entries.push(FileEntry {
            path: zip_path.join(full),
            name: name.clone(),
            rel_path: name,
            ext,
            is_dir,
            is_hidden: false,
            size,
            folder_size_computed: true,
            modified,
            created: None,
            readonly: true,
            depth: 0,
        });
    }
    Ok(entries)
}

fn apply_case(s: &str, mode: BatchCaseMode) -> String {
    match mode {
        BatchCaseMode::Keep => s.to_string(),
        BatchCaseMode::Lower => s.to_lowercase(),
        BatchCaseMode::Upper => s.to_uppercase(),
        BatchCaseMode::Title => {
            let mut out = String::with_capacity(s.len());
            let mut new_word = true;
            for ch in s.chars() {
                if ch.is_alphanumeric() {
                    if new_word {
                        for uc in ch.to_uppercase() {
                            out.push(uc);
                        }
                        new_word = false;
                    } else {
                        for lc in ch.to_lowercase() {
                            out.push(lc);
                        }
                    }
                } else {
                    out.push(ch);
                    new_word = true;
                }
            }
            out
        }
    }
}

pub fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext.to_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp"
    )
}

pub fn decode_thumbnail_rgba(path: &Path, max_dim: u32) -> Option<(usize, usize, Vec<u8>)> {
    let img = image::open(path).ok()?;
    let thumb = img.thumbnail(max_dim, max_dim).to_rgba8();
    let w = thumb.width() as usize;
    let h = thumb.height() as usize;
    Some((w, h, thumb.into_raw()))
}

pub fn load_preview(path: &Path) -> PreviewData {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) => {
            return PreviewData {
                path: path.to_path_buf(),
                is_dir: false,
                size: 0,
                modified: "-".into(),
                kind: PreviewKind::Error(e.to_string()),
            };
        }
    };

    let modified = meta
        .modified()
        .ok()
        .map(|t| DateTime::<Local>::from(t).format("%y/%m/%d %H:%M:%S").to_string())
        .unwrap_or_else(|| "-".into());

    if meta.is_dir() {
        let (mut files, mut dirs) = (0usize, 0usize);
        if let Ok(rd) = fs::read_dir(path) {
            for e in rd.flatten() {
                if e.path().is_dir() {
                    dirs += 1;
                } else {
                    files += 1;
                }
            }
        }
        return PreviewData {
            path: path.to_path_buf(),
            is_dir: true,
            size: 0,
            modified,
            kind: PreviewKind::Directory { files, dirs },
        };
    }

    let size = meta.len();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp") {
        if let Ok((w, h)) = image::image_dimensions(path) {
            return PreviewData {
                path: path.to_path_buf(),
                is_dir: false,
                size,
                modified,
                kind: PreviewKind::Image {
                    width: w,
                    height: h,
                },
            };
        }
    }

    // Read up to 64 KB for text/hex preview
    let max_bytes = 64 * 1024;
    let mut file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) => {
            return PreviewData {
                path: path.to_path_buf(),
                is_dir: false,
                size,
                modified,
                kind: PreviewKind::Error(e.to_string()),
            };
        }
    };
    let mut buf = Vec::with_capacity(max_bytes.min(size as usize + 1));
    let _ = file.by_ref().take(max_bytes as u64).read_to_end(&mut buf);
    let truncated = size as usize > max_bytes;

    // Heuristic: if contains null bytes in first 2KB, treat as binary
    let check_len = buf.len().min(2048);
    let is_binary = buf[..check_len].iter().any(|&b| b == 0);

    if !is_binary {
        if let Ok(text) = String::from_utf8(buf.clone()) {
            let total_lines = text.lines().count();
            return PreviewData {
                path: path.to_path_buf(),
                is_dir: false,
                size,
                modified,
                kind: PreviewKind::Text {
                    content: text,
                    total_lines,
                    truncated,
                },
            };
        }
        // Fallback lossy UTF-8 for common text extensions
        if matches!(
            ext.as_str(),
            "txt"
                | "md"
                | "log"
                | "csv"
                | "json"
                | "toml"
                | "yaml"
                | "yml"
                | "xml"
                | "html"
                | "css"
                | "js"
                | "ts"
                | "rs"
                | "py"
                | "ini"
                | "cfg"
                | "bat"
                | "ps1"
                | "sh"
                | "sql"
        ) {
            let text = String::from_utf8_lossy(&buf).to_string();
            let total_lines = text.lines().count();
            return PreviewData {
                path: path.to_path_buf(),
                is_dir: false,
                size,
                modified,
                kind: PreviewKind::Text {
                    content: text,
                    total_lines,
                    truncated,
                },
            };
        }
    }

    // Binary hex snippet
    let snippet_len = buf.len().min(256);
    let mut hex = String::new();
    for (i, chunk) in buf[..snippet_len].chunks(16).enumerate() {
        hex.push_str(&format!("{:04X}: ", i * 16));
        for b in chunk {
            hex.push_str(&format!("{:02X} ", b));
        }
        hex.push('\n');
    }
    PreviewData {
        path: path.to_path_buf(),
        is_dir: false,
        size,
        modified,
        kind: PreviewKind::Binary { hex_snippet: hex },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_regex_capture_groups() {
        assert_eq!(
            simple_regex_replace("IMG_2026_001", r"^IMG_(\d+)", "PHOTO_$1", true),
            "PHOTO_2026_001"
        );
        assert_eq!(
            simple_regex_replace("2026-12-27_report", r"(\d+)-(\d+)-(\d+)", "$1$2$3", false),
            "20261227_report"
        );
    }

    #[test]
    fn test_regex_whitespace_and_end_anchor() {
        assert_eq!(
            simple_regex_replace("hello   world\tfoo", r"\s+", "_", false),
            "hello_world_foo"
        );
        assert_eq!(
            simple_regex_replace("notes_bak", r"_bak$", "", true),
            "notes"
        );
        assert_eq!(
            simple_regex_replace("notes_BAK", r"_bak$", "", true),
            "notes"
        );
        assert_eq!(
            simple_regex_replace("notes_BAK", r"_bak$", "", false),
            "notes_BAK"
        );
    }

    #[test]
    fn test_regex_char_class_and_no_panic_on_malformed() {
        assert_eq!(
            simple_regex_replace("abc123def", r"[0-9]+", "X", false),
            "abcXdef"
        );
        // Unclosed group or bracket must never panic
        let _ = simple_regex_replace("abc", r"(abc", "X", false);
        let _ = simple_regex_replace("abc", r"[abc", "X", false);
    }

    #[test]
    fn test_format_size_dopus_style() {
        assert_eq!(format_size(0), "0 bytes");
        assert_eq!(format_size(406), "406 bytes");
        assert_eq!(format_size(2048), "2.00 KB");
        assert_eq!(format_size(7 * 1024 * 1024), "7.00 MB");
    }

    #[test]
    fn test_read_zip_entries_roundtrip() {
        let tmp = std::env::temp_dir().join("open_opus_test_zip");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let f1 = tmp.join("hello.txt");
        fs::write(&f1, b"hello open opus").unwrap();
        let zip_path = tmp.join("sample.zip");
        let ps = format!(
            "Compress-Archive -Path '{}' -DestinationPath '{}' -Force",
            f1.display(),
            zip_path.display()
        );
        let status = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .status()
            .unwrap();
        assert!(status.success());

        let entries = read_zip_entries(&zip_path).expect("read_zip_entries should succeed");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "hello.txt");
        assert_eq!(entries[0].size, 15);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_breadcrumb_segments_windows_absolute() {
        let segs = build_breadcrumb_segments(Path::new(r"C:\Users\alice\Downloads\项目文档"));
        assert_eq!(segs.len(), 5);
        assert_eq!(segs[0], ("C:".into(), PathBuf::from(r"C:\")));
        assert_eq!(segs[1], ("Users".into(), PathBuf::from(r"C:\Users")));
        assert_eq!(segs[2], ("alice".into(), PathBuf::from(r"C:\Users\alice")));
        assert_eq!(segs[3], ("Downloads".into(), PathBuf::from(r"C:\Users\alice\Downloads")));
        assert_eq!(segs[4], ("项目文档".into(), PathBuf::from(r"C:\Users\alice\Downloads\项目文档")));
        for (_, p) in &segs {
            assert!(p.is_absolute(), "segment path must be absolute: {:?}", p);
        }
        let root_segs = build_breadcrumb_segments(Path::new(r"D:\"));
        assert_eq!(root_segs, vec![("D:".into(), PathBuf::from(r"D:\"))]);
    }

    #[test]
    fn test_read_dir_flat_copy_move_size_and_unique() {
        let tmp = std::env::temp_dir().join("open_opus_test_fs_all");
        let _ = fs::remove_dir_all(&tmp);
        let src = tmp.join("src");
        let sub = src.join("sub_中文");
        let dst = tmp.join("dst");
        fs::create_dir_all(&sub).unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("a.txt"), b"12345").unwrap();
        fs::write(sub.join("b.log"), b"1234567890").unwrap();

        let std_entries = read_directory(&src).unwrap();
        assert_eq!(std_entries.len(), 2);

        let flat_entries = read_directory_flat(&src, 100).unwrap();
        assert_eq!(flat_entries.len(), 2);
        assert!(flat_entries.iter().any(|e| e.rel_path.contains("sub_中文")));

        assert_eq!(calc_folder_size(&src), 15);

        let copied_dir = dst.join("src_copy");
        copy_recursive(&src, &copied_dir).unwrap();
        assert_eq!(calc_folder_size(&copied_dir), 15);

        let u1 = unique_target_path(&src, "a.txt");
        assert_eq!(u1.file_name().unwrap().to_string_lossy(), "a (1).txt");

        let moved_file = dst.join("a_moved.txt");
        move_item(&src.join("a.txt"), &moved_file).unwrap();
        assert!(moved_file.exists());
        assert!(!src.join("a.txt").exists());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_batch_rename_all_modes() {
        let entry = FileEntry {
            path: PathBuf::from(r"C:\test\IMG_2026_01.JPG"),
            name: "IMG_2026_01.JPG".into(),
            rel_path: "IMG_2026_01.JPG".into(),
            ext: "JPG".into(),
            is_dir: false,
            is_hidden: false,
            size: 100,
            folder_size_computed: true,
            modified: None,
            created: None,
            readonly: false,
            depth: 0,
        };
        let mut rule = BatchRenameRule::default();
        rule.find = "IMG".into();
        rule.replace = "PIC".into();
        rule.prefix = "pre_".into();
        rule.suffix = "_suf".into();
        rule.use_numbering = true;
        rule.num_start = 5;
        rule.num_padding = 3;
        rule.case_mode = BatchCaseMode::Lower;
        rule.apply_to_ext = true;
        assert_eq!(compute_batch_new_name(&entry, 0, &rule), "pre_pic_2026_01_suf_005.jpg");
    }

    #[test]
    fn test_sync_compare_and_preview_and_disk_space() {
        let tmp = std::env::temp_dir().join("open_opus_test_sync");
        let _ = fs::remove_dir_all(&tmp);
        let l = tmp.join("left");
        let r = tmp.join("right");
        fs::create_dir_all(&l).unwrap();
        fs::create_dir_all(&r).unwrap();
        fs::write(l.join("only_l.txt"), b"abc").unwrap();
        fs::write(r.join("only_r.txt"), b"xyz").unwrap();
        fs::write(l.join("same.txt"), b"1234").unwrap();
        fs::write(r.join("same.txt"), b"1234").unwrap();
        fs::write(l.join("bin.dat"), &[0u8, 1, 2, 0, 0xff]).unwrap();

        let diffs = sync_compare_dirs(&l, &r);
        assert!(diffs.iter().any(|d| d.name == "only_l.txt" && d.status == SyncStatus::LeftOnly));
        assert!(diffs.iter().any(|d| d.name == "only_r.txt" && d.status == SyncStatus::RightOnly));

        let txt_prev = load_preview(&l.join("same.txt"));
        assert!(matches!(txt_prev.kind, PreviewKind::Text { .. }));
        let bin_prev = load_preview(&l.join("bin.dat"));
        assert!(matches!(bin_prev.kind, PreviewKind::Binary { .. }));
        let dir_prev = load_preview(&l);
        assert!(matches!(dir_prev.kind, PreviewKind::Directory { files: 3, dirs: 0 }));

        let (free, total) = get_disk_space(Path::new(r"C:\")).expect("C:\\ disk space");
        assert!(total > 0 && free <= total);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_tab_sort_filter_title_and_config_serde() {
        let mut tab = crate::models::TabState::new(1, PathBuf::from(r"C:\Users\alice\2026-01-01_超级无敌非常长的一个测试文件夹名字用来验证截断"));
        assert!(tab.title().ends_with('…'));
        assert!(tab.title().chars().count() <= 24);

        tab.entries = vec![
            FileEntry {
                path: PathBuf::from(r"C:\z_file.txt"),
                name: "z_file.txt".into(),
                rel_path: "z_file.txt".into(),
                ext: "txt".into(),
                is_dir: false,
                is_hidden: false,
                size: 100,
                folder_size_computed: true,
                modified: None,
                created: None,
                readonly: false,
                depth: 0,
            },
            FileEntry {
                path: PathBuf::from(r"C:\a_dir"),
                name: "a_dir".into(),
                rel_path: "a_dir".into(),
                ext: String::new(),
                is_dir: true,
                is_hidden: false,
                size: 0,
                folder_size_computed: false,
                modified: None,
                created: None,
                readonly: false,
                depth: 0,
            },
            FileEntry {
                path: PathBuf::from(r"C:\.hidden"),
                name: ".hidden".into(),
                rel_path: ".hidden".into(),
                ext: String::new(),
                is_dir: false,
                is_hidden: true,
                size: 1,
                folder_size_computed: true,
                modified: None,
                created: None,
                readonly: false,
                depth: 0,
            },
        ];
        tab.apply_sort_and_filter(false);
        assert_eq!(tab.filtered_indices.len(), 2);
        assert!(tab.entries[tab.filtered_indices[0]].is_dir);

        tab.apply_sort_and_filter(true);
        assert_eq!(tab.filtered_indices.len(), 3);

        tab.filter_text = "z_file".into();
        tab.apply_sort_and_filter(true);
        assert_eq!(tab.filtered_indices.len(), 1);

        let cfg = AppConfig::default();
        let json = serde_json::to_string(&cfg).unwrap();
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.config_version, 2);
        assert_eq!(back.dual_pane, true);
        assert_eq!(back.show_tree, false);
        assert_eq!(back.show_preview, false);
    }

    #[test]
    fn test_expandable_folders_duplicates_search_and_pie_breakdown() {
        let tmp = std::env::temp_dir().join("open_opus_test_wave2");
        let _ = fs::remove_dir_all(&tmp);
        let sub = tmp.join("sub");
        fs::create_dir_all(&sub).unwrap();
        fs::write(tmp.join("dup1.txt"), b"identical-content-12345").unwrap();
        fs::write(sub.join("dup2.txt"), b"identical-content-12345").unwrap();
        fs::write(sub.join("unique.md"), b"# hello").unwrap();

        // Expandable folders
        let mut expanded = HashSet::new();
        expanded.insert(sub.clone());
        let list = read_directory_expanded(&tmp, &expanded, false, SortColumn::Name, SortOrder::Asc).unwrap();
        assert!(list.iter().any(|e| e.name == "sub" && e.depth == 0));
        assert!(list.iter().any(|e| e.name == "dup2.txt" && e.depth == 1));
        assert!(list.iter().any(|e| e.name == "unique.md" && e.depth == 1));

        // Duplicate finder
        let dupes = find_duplicates(&tmp, 1);
        assert_eq!(dupes.len(), 1);
        assert_eq!(dupes[0].files.len(), 2);

        // Search
        let (hits, _) = search_files("unique", &tmp, 50);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "unique.md");

        // Pie chart breakdown
        let bd = compute_ext_breakdown(&list);
        assert!(bd.iter().any(|(ext, count, _)| ext == "TXT" && *count == 2));
        assert!(bd.iter().any(|(ext, count, _)| ext == "MD" && *count == 1));

        // Self-recursion guard
        let err = copy_recursive(&tmp, &tmp.join("sub").join("nested_self"));
        assert!(err.is_err());

        // Thumbnail decode test on real generated PNG
        let png_path = tmp.join("mini.png");
        let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([0x22, 0xa9, 0xff, 255]));
        img.save(&png_path).unwrap();
        let (tw, th, rgba) = decode_thumbnail_rgba(&png_path, 16).expect("decode_thumbnail_rgba");
        assert!(tw <= 16 && th <= 16 && rgba.len() == tw * th * 4);

        let _ = fs::remove_dir_all(&tmp);
    }
}

pub fn get_disk_space(path: &Path) -> Option<(u64, u64)> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        extern "system" {
            fn GetDiskFreeSpaceExW(
                lp_directory_name: *const u16,
                lp_free_bytes_available: *mut u64,
                lp_total_number_of_bytes: *mut u64,
                lp_total_number_of_free_bytes: *mut u64,
            ) -> i32;
        }
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);
        let mut free_avail = 0u64;
        let mut total = 0u64;
        let mut total_free = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(wide.as_ptr(), &mut free_avail, &mut total, &mut total_free)
        };
        if ok != 0 && total > 0 {
            return Some((free_avail, total));
        }
    }
    None
}

pub fn sync_compare_dirs(left: &Path, right: &Path) -> Vec<SyncDiffItem> {
    let mut map_l: BTreeMap<String, (bool, u64, Option<std::time::SystemTime>)> = BTreeMap::new();
    let mut map_r: BTreeMap<String, (bool, u64, Option<std::time::SystemTime>)> = BTreeMap::new();

    if let Ok(rd) = fs::read_dir(left) {
        for e in rd.flatten() {
            if let Ok(m) = e.metadata() {
                let name = e.file_name().to_string_lossy().to_string();
                let is_dir = m.is_dir();
                let size = if is_dir { 0 } else { m.len() };
                map_l.insert(name, (is_dir, size, m.modified().ok()));
            }
        }
    }
    if let Ok(rd) = fs::read_dir(right) {
        for e in rd.flatten() {
            if let Ok(m) = e.metadata() {
                let name = e.file_name().to_string_lossy().to_string();
                let is_dir = m.is_dir();
                let size = if is_dir { 0 } else { m.len() };
                map_r.insert(name, (is_dir, size, m.modified().ok()));
            }
        }
    }

    let mut all_names: std::collections::BTreeSet<String> = map_l.keys().cloned().collect();
    for k in map_r.keys() {
        all_names.insert(k.clone());
    }

    let mut items = Vec::with_capacity(all_names.len());
    for name in all_names {
        let l = map_l.get(&name);
        let r = map_r.get(&name);
        let (is_dir, left_size, right_size, status) = match (l, r) {
            (Some((d, ls, _)), None) => (*d, Some(*ls), None, SyncStatus::LeftOnly),
            (None, Some((d, rs, _))) => (*d, None, Some(*rs), SyncStatus::RightOnly),
            (Some((ld, ls, lt)), Some((_, rs, rt))) => {
                let st = if *ld {
                    SyncStatus::Same
                } else if let (Some(t1), Some(t2)) = (lt, rt) {
                    let secs1 = t1.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                    let secs2 = t2.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                    if secs1 > secs2 + 1 {
                        SyncStatus::LeftNewer
                    } else if secs2 > secs1 + 1 {
                        SyncStatus::RightNewer
                    } else if ls != rs {
                        SyncStatus::DiffSize
                    } else {
                        SyncStatus::Same
                    }
                } else if ls != rs {
                    SyncStatus::DiffSize
                } else {
                    SyncStatus::Same
                };
                (*ld, Some(*ls), Some(*rs), st)
            }
            (None, None) => continue,
        };
        items.push(SyncDiffItem {
            name,
            is_dir,
            left_size,
            right_size,
            status,
        });
    }
    items
}

pub fn spawn_archive_zip(items: Vec<PathBuf>, archive_path: PathBuf, tx: Sender<OpEvent>) {
    std::thread::spawn(move || {
        let _ = tx.send(OpEvent::Progress {
            label: "打包 ZIP".into(),
            current: 1,
            total: 1,
            current_file: archive_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
        });

        let paths_arg = items
            .iter()
            .map(|p| format!("'{}'", p.display().to_string().replace('\'', "''")))
            .collect::<Vec<_>>()
            .join(", ");
        let dest_arg = archive_path.display().to_string().replace('\'', "''");
        let ps_cmd = format!(
            "Compress-Archive -Path @({}) -DestinationPath '{}' -Force",
            paths_arg, dest_arg
        );

        let res = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps_cmd])
            .output();

        match res {
            Ok(out) if out.status.success() => {
                let _ = tx.send(OpEvent::Done {
                    summary: format!("已创建压缩包: {}", archive_path.display()),
                    refresh_left: true,
                    refresh_right: true,
                    error: None,
                });
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let _ = tx.send(OpEvent::Done {
                    summary: "压缩失败".into(),
                    refresh_left: false,
                    refresh_right: false,
                    error: Some(err),
                });
            }
            Err(e) => {
                let _ = tx.send(OpEvent::Done {
                    summary: "压缩失败".into(),
                    refresh_left: false,
                    refresh_right: false,
                    error: Some(e.to_string()),
                });
            }
        }
    });
}

pub fn spawn_extract_zip(archive_path: PathBuf, dest_dir: PathBuf, tx: Sender<OpEvent>) {
    std::thread::spawn(move || {
        let _ = tx.send(OpEvent::Progress {
            label: "解压 ZIP".into(),
            current: 1,
            total: 1,
            current_file: archive_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
        });

        let src_arg = archive_path.display().to_string().replace('\'', "''");
        let dst_arg = dest_dir.display().to_string().replace('\'', "''");
        let ps_cmd = format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
            src_arg, dst_arg
        );

        let res = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps_cmd])
            .output();

        match res {
            Ok(out) if out.status.success() => {
                let _ = tx.send(OpEvent::Done {
                    summary: format!("已解压至: {}", dest_dir.display()),
                    refresh_left: true,
                    refresh_right: true,
                    error: None,
                });
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let _ = tx.send(OpEvent::Done {
                    summary: "解压失败".into(),
                    refresh_left: false,
                    refresh_right: false,
                    error: Some(err),
                });
            }
            Err(e) => {
                let _ = tx.send(OpEvent::Done {
                    summary: "解压失败".into(),
                    refresh_left: false,
                    refresh_right: false,
                    error: Some(e.to_string()),
                });
            }
        }
    });
}

pub fn open_terminal_at(dir: &Path) {
    #[cfg(windows)]
    {
        let escaped = dir.display().to_string().replace('\'', "''");
        let _ = std::process::Command::new("cmd")
            .args([
                "/C",
                "start",
                "powershell",
                "-NoExit",
                "-Command",
                &format!("Set-Location -LiteralPath '{}'", escaped),
            ])
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = open::that(dir);
    }
}

pub fn reveal_in_explorer(path: &Path) {
    #[cfg(windows)]
    {
        if path.is_dir() {
            let _ = std::process::Command::new("explorer").arg(path).spawn();
        } else {
            let _ = std::process::Command::new("explorer")
                .arg(format!("/select,{}", path.display()))
                .spawn();
        }
    }
    #[cfg(not(windows))]
    {
        let target = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let _ = open::that(target);
    }
}
