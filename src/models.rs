use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    pub rel_path: String,
    pub ext: String,
    pub is_dir: bool,
    pub is_hidden: bool,
    pub size: u64,
    pub folder_size_computed: bool,
    pub modified: Option<DateTime<Local>>,
    #[allow(dead_code)]
    pub created: Option<DateTime<Local>>,
    #[allow(dead_code)]
    pub readonly: bool,
    /// Indentation depth for Directory Opus 13 Expandable Folders (0 = top level).
    pub depth: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Name,
    Ext,
    Size,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Asc,
    Desc,
}

impl SortOrder {
    pub fn toggle(self) -> Self {
        match self {
            SortOrder::Asc => SortOrder::Desc,
            SortOrder::Desc => SortOrder::Asc,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneSide {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Standard,
    FlatView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayMode {
    Details,
    Thumbnails,
}

#[derive(Debug, Clone)]
pub struct TabState {
    #[allow(dead_code)]
    pub id: u64,
    pub path: PathBuf,
    pub address_input: String,
    pub filter_text: String,
    pub entries: Vec<FileEntry>,
    pub filtered_indices: Vec<usize>,
    pub selected: HashSet<PathBuf>,
    pub last_clicked_idx: Option<usize>,
    pub sort_col: SortColumn,
    pub sort_order: SortOrder,
    pub view_mode: ViewMode,
    pub display_mode: DisplayMode,
    pub loading_dir: bool,
    pub dir_gen: u64,
    pub history_back: Vec<PathBuf>,
    pub history_forward: Vec<PathBuf>,
    pub error_msg: Option<String>,
    #[allow(dead_code)]
    pub loading_flat: bool,
    /// When Some(zip_path), this tab is virtually browsing inside a ZIP archive.
    pub zip_archive: Option<PathBuf>,
    /// Expanded subfolder paths for inline Expandable Folders (DOpus 13).
    pub expanded_inline: HashSet<PathBuf>,
    /// Locked tab cannot be closed accidentally.
    pub locked: bool,
    /// When Some(name), this tab is viewing a virtual File Collection.
    pub collection_name: Option<String>,
}

impl TabState {
    pub fn new(id: u64, path: PathBuf) -> Self {
        let addr = path.to_string_lossy().to_string();
        Self {
            id,
            path,
            address_input: addr,
            filter_text: String::new(),
            entries: Vec::new(),
            filtered_indices: Vec::new(),
            selected: HashSet::new(),
            last_clicked_idx: None,
            sort_col: SortColumn::Name,
            sort_order: SortOrder::Asc,
            view_mode: ViewMode::Standard,
            display_mode: DisplayMode::Details,
            loading_dir: false,
            dir_gen: 0,
            history_back: Vec::new(),
            history_forward: Vec::new(),
            error_msg: None,
            loading_flat: false,
            zip_archive: None,
            expanded_inline: HashSet::new(),
            locked: false,
            collection_name: None,
        }
    }

    pub fn title(&self) -> String {
        if let Some(ref col) = self.collection_name {
            return format!("[集合] {}", col);
        }
        let path_str = self.path.to_string_lossy();
        let drive_prefix = if path_str.len() >= 2 && path_str.as_bytes()[1] == b':' {
            let letter = path_str.chars().next().unwrap_or(' ').to_ascii_uppercase();
            format!("({}:) ", letter)
        } else {
            String::new()
        };
        let raw = if let Some(name) = self.path.file_name() {
            let s = name.to_string_lossy().to_string();
            if !s.is_empty() {
                format!("{}{}", drive_prefix, s)
            } else {
                path_str.to_string()
            }
        } else {
            path_str.to_string()
        };
        // Truncate overly long folder names cleanly for tab bar
        let chars: Vec<char> = raw.chars().collect();
        if chars.len() > 24 {
            let head: String = chars.into_iter().take(23).collect();
            format!("{}…", head)
        } else {
            raw
        }
    }

    pub fn apply_sort_and_filter(&mut self, show_hidden: bool) {
        // When inline folders are expanded, preserve tree-order emitted by read_directory_expanded
        if !self.expanded_inline.is_empty() && self.view_mode == ViewMode::Standard {
            let query = self.filter_text.trim().to_lowercase();
            self.filtered_indices = self
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| {
                    if !show_hidden && e.is_hidden {
                        return false;
                    }
                    if query.is_empty() {
                        return true;
                    }
                    e.name.to_lowercase().contains(&query)
                        || e.rel_path.to_lowercase().contains(&query)
                })
                .map(|(i, _)| i)
                .collect();
            return;
        }
        let query = self.filter_text.trim().to_lowercase();
        let mut indices: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if !show_hidden && e.is_hidden {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                e.name.to_lowercase().contains(&query)
                    || e.rel_path.to_lowercase().contains(&query)
            })
            .map(|(i, _)| i)
            .collect();

        let sort_col = self.sort_col;
        let sort_order = self.sort_order;
        let entries = &self.entries;

        indices.sort_by(|&a, &b| {
            let ea = &entries[a];
            let eb = &entries[b];
            // Folders always on top (classic Directory Opus behavior)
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

        self.filtered_indices = indices;
    }

    pub fn selected_entries(&self) -> Vec<FileEntry> {
        self.entries
            .iter()
            .filter(|e| self.selected.contains(&e.path))
            .cloned()
            .collect()
    }

    #[allow(dead_code)]
    pub fn selected_total_size(&self) -> u64 {
        self.entries
            .iter()
            .filter(|e| self.selected.contains(&e.path))
            .map(|e| e.size)
            .sum()
    }
}

#[derive(Debug, Clone)]
pub struct PaneState {
    pub tabs: Vec<TabState>,
    pub active_tab: usize,
    pub col_name_w: f32,
    pub col_ext_w: f32,
    pub col_size_w: f32,
    pub col_date_w: f32,
}

impl PaneState {
    pub fn new(initial_tab: TabState) -> Self {
        Self {
            tabs: vec![initial_tab],
            active_tab: 0,
            col_name_w: 300.0,
            col_ext_w: 44.0,
            col_size_w: 78.0,
            col_date_w: 76.0,
        }
    }

    pub fn tab(&self) -> &TabState {
        &self.tabs[self.active_tab.min(self.tabs.len().saturating_sub(1))]
    }

    pub fn tab_mut(&mut self) -> &mut TabState {
        let idx = self.active_tab.min(self.tabs.len().saturating_sub(1));
        self.active_tab = idx;
        &mut self.tabs[idx]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub config_version: u32,
    pub dark_mode: bool,
    pub dual_pane: bool,
    pub show_tree: bool,
    pub show_preview: bool,
    pub show_hidden: bool,
    pub favorites: Vec<PathBuf>,
    pub last_left_path: Option<PathBuf>,
    pub last_right_path: Option<PathBuf>,
    #[serde(default = "default_name_w")]
    pub col_name_w: f32,
    #[serde(default = "default_ext_w")]
    pub col_ext_w: f32,
    #[serde(default = "default_size_w")]
    pub col_size_w: f32,
    #[serde(default = "default_date_w")]
    pub col_date_w: f32,
    #[serde(default)]
    pub collections: std::collections::BTreeMap<String, Vec<PathBuf>>,
    #[serde(default)]
    pub tab_groups: std::collections::BTreeMap<String, (Vec<PathBuf>, Vec<PathBuf>)>,
}

fn default_name_w() -> f32 { 300.0 }
fn default_ext_w() -> f32 { 44.0 }
fn default_size_w() -> f32 { 78.0 }
fn default_date_w() -> f32 { 76.0 }

impl Default for AppConfig {
    fn default() -> Self {
        let mut favorites = Vec::new();
        if let Some(d) = dirs::desktop_dir() {
            favorites.push(d);
        }
        if let Some(d) = dirs::download_dir() {
            favorites.push(d);
        }
        if let Some(d) = dirs::document_dir() {
            favorites.push(d);
        }
        if let Some(d) = dirs::home_dir() {
            favorites.push(d);
        }
        Self {
            config_version: 2,
            dark_mode: true,
            dual_pane: true,
            show_tree: false,
            show_preview: false,
            show_hidden: false,
            favorites,
            last_left_path: None,
            last_right_path: None,
            col_name_w: default_name_w(),
            col_ext_w: default_ext_w(),
            col_size_w: default_size_w(),
            col_date_w: default_date_w(),
            collections: std::collections::BTreeMap::new(),
            tab_groups: std::collections::BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum OpEvent {
    Progress {
        label: String,
        current: usize,
        total: usize,
        current_file: String,
    },
    Done {
        summary: String,
        refresh_left: bool,
        refresh_right: bool,
        error: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchCaseMode {
    Keep,
    Lower,
    Upper,
    Title,
}

#[derive(Debug, Clone)]
pub struct BatchRenameRule {
    pub find: String,
    pub replace: String,
    pub prefix: String,
    pub suffix: String,
    pub use_numbering: bool,
    pub num_start: usize,
    pub num_padding: usize,
    pub case_mode: BatchCaseMode,
    pub apply_to_ext: bool,
    pub use_regex: bool,
    pub case_insensitive: bool,
}

impl Default for BatchRenameRule {
    fn default() -> Self {
        Self {
            find: String::new(),
            replace: String::new(),
            prefix: String::new(),
            suffix: String::new(),
            use_numbering: false,
            num_start: 1,
            num_padding: 3,
            case_mode: BatchCaseMode::Keep,
            apply_to_ext: false,
            use_regex: false,
            case_insensitive: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PreviewData {
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: String,
    pub kind: PreviewKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncStatus {
    LeftOnly,
    RightOnly,
    LeftNewer,
    RightNewer,
    DiffSize,
    Same,
}

#[derive(Debug, Clone)]
pub struct SyncDiffItem {
    pub name: String,
    pub is_dir: bool,
    pub left_size: Option<u64>,
    pub right_size: Option<u64>,
    pub status: SyncStatus,
}

#[derive(Debug, Clone)]
pub struct DuplicateGroup {
    pub size: u64,
    pub hash: u64,
    pub files: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub enum PreviewKind {
    Text {
        content: String,
        total_lines: usize,
        truncated: bool,
    },
    Image {
        width: u32,
        height: u32,
    },
    Binary {
        hex_snippet: String,
    },
    Directory {
        files: usize,
        dirs: usize,
    },
    #[allow(dead_code)]
    Empty,
    Error(String),
}
