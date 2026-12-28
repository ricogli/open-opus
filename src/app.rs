use crate::dopus_config::DopusConfig;
use crate::fs_ops::{
    build_breadcrumb_segments, calc_folder_size, compute_batch_new_name, compute_ext_breakdown,
    decode_thumbnail_rgba, find_duplicates, format_relative_date, get_disk_space, is_image_ext,
    is_modified_within_30_days, list_drives, list_subdirs, load_config, load_preview,
    open_terminal_at, read_collection_entries, read_directory, read_directory_expanded,
    read_directory_flat, read_zip_entries, reveal_in_explorer, save_config, search_files,
    spawn_archive_zip, spawn_copy_or_move, spawn_delete, spawn_extract_zip, sync_compare_dirs,
    OpControl,
};
use crate::icons::{
    draw_chevron, draw_drive_icon, draw_file_icon, draw_folder_icon, draw_zip_icon, tool_button,
    ToolIcon,
};
use crate::models::{
    AppConfig, BatchCaseMode, BatchRenameRule, DisplayMode, DuplicateGroup, FileEntry, OpEvent,
    PaneSide, PaneState, PreviewData, PreviewKind, SearchHit, SortColumn, SortOrder, SyncDiffItem,
    SyncStatus, TabState, ViewMode,
};
use crate::shell_icons::ShellIconCache;
use crate::theme::{apply_egui_theme, ThemePalette};
use eframe::egui::{
    self, Align, Context, Key, Layout, RichText, ScrollArea, Sense, Stroke, TextEdit,
    TextureHandle, Ui, Vec2,
};
use egui_extras::{Column, TableBuilder};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

#[derive(Debug, Clone)]
enum ModalState {
    None,
    NewFolder {
        pane: PaneSide,
        name: String,
    },
    Rename {
        pane: PaneSide,
        target: PathBuf,
        new_name: String,
    },
    DeleteConfirm {
        items: Vec<PathBuf>,
        use_recycle_bin: bool,
    },
    BatchRename {
        pane: PaneSide,
        entries: Vec<FileEntry>,
        rule: BatchRenameRule,
    },
    Properties {
        entry: FileEntry,
        folder_stats: Option<(usize, usize, u64)>,
    },
    SyncCompare {
        left_dir: PathBuf,
        right_dir: PathBuf,
        items: Vec<SyncDiffItem>,
        show_same: bool,
    },
    DuplicateFinder {
        root: PathBuf,
        groups: Vec<DuplicateGroup>,
        scanning: bool,
        gen_id: u64,
    },
    InstantSearch {
        query: String,
        scope: PathBuf,
        used_everything: bool,
        hits: Vec<SearchHit>,
        searching: bool,
        gen_id: u64,
    },
    SaveTabGroup {
        name: String,
    },
    PieChart {
        title: String,
        breakdown: Vec<(String, usize, u64)>,
    },
    Help,
}

#[derive(Debug)]
enum BgEvent {
    DuplicatesReady {
        gen_id: u64,
        groups: Vec<DuplicateGroup>,
    },
    SearchReady {
        gen_id: u64,
        used_everything: bool,
        hits: Vec<SearchHit>,
    },
    FolderSizesReady {
        pane: PaneSide,
        tab_id: u64,
        sizes: Vec<(PathBuf, u64)>,
    },
    PropsStatsReady {
        target: PathBuf,
        dirs: usize,
        files: usize,
        total_bytes: u64,
    },
    ZipEntriesReady {
        pane: PaneSide,
        tab_id: u64,
        zip_path: PathBuf,
        result: Result<Vec<FileEntry>, String>,
    },
    DirEntriesReady {
        pane: PaneSide,
        tab_id: u64,
        gen_id: u64,
        result: Result<Vec<FileEntry>, String>,
    },
    ThumbReady {
        path: PathBuf,
        rgba: Option<(usize, usize, Vec<u8>)>,
    },
}

#[derive(Debug, Clone)]
struct ActiveOpProgress {
    label: String,
    current: usize,
    total: usize,
    current_file: String,
}

pub struct OpenOpusApp {
    config: AppConfig,
    dopus: DopusConfig,
    left: PaneState,
    right: PaneState,
    active_pane: PaneSide,
    next_tab_id: u64,
    drives: Vec<PathBuf>,
    expanded_dirs: HashSet<PathBuf>,
    tree_cache: HashMap<PathBuf, Vec<PathBuf>>,
    preview_data: Option<PreviewData>,
    preview_texture: Option<(PathBuf, TextureHandle)>,
    last_preview_path: Option<PathBuf>,
    modal: ModalState,
    status_message: String,
    status_is_error: bool,
    op_tx: Sender<OpEvent>,
    op_rx: Receiver<OpEvent>,
    bg_tx: Sender<BgEvent>,
    bg_rx: Receiver<BgEvent>,
    bg_gen: u64,
    active_op: Option<ActiveOpProgress>,
    op_ctrl: OpControl,
    shell_icons: ShellIconCache,
    thumb_cache: HashMap<PathBuf, Option<TextureHandle>>,
    thumb_pending: HashSet<PathBuf>,
    focus_address_bar: Option<PaneSide>,
    focus_filter_bar: Option<PaneSide>,
    editing_address: Option<PaneSide>,
    disk_space_cache: HashMap<String, (u64, u64)>,
    clipboard: Option<(Vec<PathBuf>, bool)>, // (items, is_cut)
    dragging: Option<(PaneSide, Vec<PathBuf>)>,
    modal_needs_focus: bool,
    theme_applied_dark: bool,
}

impl OpenOpusApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = load_config();
        let dopus = DopusConfig::load_from_dir(&DopusConfig::default_config_dir());
        apply_egui_theme(&cc.egui_ctx, config.dark_mode);

        let drives = list_drives();
        let default_left = config
            .last_left_path
            .clone()
            .filter(|p| p.exists())
            .or_else(dirs::home_dir)
            .or_else(|| drives.first().cloned())
            .unwrap_or_else(|| PathBuf::from("."));
        let default_right = config
            .last_right_path
            .clone()
            .filter(|p| p.exists())
            .or_else(dirs::download_dir)
            .or_else(|| drives.first().cloned())
            .unwrap_or_else(|| default_left.clone());

        let mut left_tab = TabState::new(1, default_left.clone());
        let mut right_tab = TabState::new(2, default_right.clone());
        Self::load_tab_entries(&mut left_tab, config.show_hidden);
        Self::load_tab_entries(&mut right_tab, config.show_hidden);

        let (op_tx, op_rx) = channel();
        let (bg_tx, bg_rx) = channel();

        let mut expanded_dirs = HashSet::new();
        for d in &drives {
            expanded_dirs.insert(d.clone());
        }

        let mut left_pane = PaneState::new(left_tab);
        let mut right_pane = PaneState::new(right_tab);
        left_pane.col_name_w = config.col_name_w;
        left_pane.col_ext_w = config.col_ext_w;
        left_pane.col_size_w = config.col_size_w;
        left_pane.col_date_w = config.col_date_w;
        right_pane.col_name_w = config.col_name_w;
        right_pane.col_ext_w = config.col_ext_w;
        right_pane.col_size_w = config.col_size_w;
        right_pane.col_date_w = config.col_date_w;

        let status_message = if let Some(ref dir) = dopus.loaded_from {
            format!(
                "已实时载入 DOpus 配置: {} ({} 颜色 / {} 扩展名规则)",
                dir.display(),
                dopus.named_colors_dark.len(),
                dopus.ext_rules.len()
            )
        } else {
            "就绪 · 按 F1 查看快捷键 · 开源 Directory Opus 替代方案".into()
        };

        Self {
            theme_applied_dark: config.dark_mode,
            config,
            dopus,
            left: left_pane,
            right: right_pane,
            active_pane: PaneSide::Left,
            next_tab_id: 3,
            drives,
            expanded_dirs,
            tree_cache: HashMap::new(),
            preview_data: None,
            preview_texture: None,
            last_preview_path: None,
            modal: ModalState::None,
            status_message,
            status_is_error: false,
            op_tx,
            op_rx,
            bg_tx,
            bg_rx,
            bg_gen: 1,
            active_op: None,
            op_ctrl: OpControl::new(),
            shell_icons: ShellIconCache::default(),
            thumb_cache: HashMap::new(),
            thumb_pending: HashSet::new(),
            focus_address_bar: None,
            focus_filter_bar: None,
            editing_address: None,
            disk_space_cache: HashMap::new(),
            clipboard: None,
            dragging: None,
            modal_needs_focus: false,
        }
    }

    fn pane(&self, side: PaneSide) -> &PaneState {
        match side {
            PaneSide::Left => &self.left,
            PaneSide::Right => &self.right,
        }
    }

    fn pane_mut(&mut self, side: PaneSide) -> &mut PaneState {
        match side {
            PaneSide::Left => &mut self.left,
            PaneSide::Right => &mut self.right,
        }
    }

    fn opposite(side: PaneSide) -> PaneSide {
        match side {
            PaneSide::Left => PaneSide::Right,
            PaneSide::Right => PaneSide::Left,
        }
    }

    fn load_tab_entries(tab: &mut TabState, show_hidden: bool) {
        tab.error_msg = None;
        let res = if let Some(zip_path) = tab.zip_archive.clone() {
            read_zip_entries(&zip_path)
        } else {
            match tab.view_mode {
                ViewMode::Standard => {
                    if tab.expanded_inline.is_empty() {
                        read_directory(&tab.path)
                    } else {
                        read_directory_expanded(
                            &tab.path,
                            &tab.expanded_inline,
                            show_hidden,
                            tab.sort_col,
                            tab.sort_order,
                        )
                    }
                }
                ViewMode::FlatView => read_directory_flat(&tab.path, 5000),
            }
        };
        match res {
            Ok(entries) => {
                tab.entries = entries;
                tab.selected.retain(|p| tab.entries.iter().any(|e| &e.path == p));
                tab.apply_sort_and_filter(show_hidden);
            }
            Err(err) => {
                tab.entries.clear();
                tab.filtered_indices.clear();
                tab.error_msg = Some(err);
            }
        }
    }

    /// Non-blocking async directory loader: scans Standard / Expandable / FlatView off the UI thread.
    fn spawn_load_pane_tab(&mut self, side: PaneSide) {
        let show_hidden = self.config.show_hidden;
        self.bg_gen += 1;
        let gen_id = self.bg_gen;
        let tab = self.pane_mut(side).tab_mut();
        tab.error_msg = None;
        tab.loading_dir = true;
        tab.dir_gen = gen_id;

        let tab_id = tab.id;
        let path = tab.path.clone();
        let view_mode = tab.view_mode;
        let expanded = tab.expanded_inline.clone();
        let sort_col = tab.sort_col;
        let sort_order = tab.sort_order;
        let zip_archive = tab.zip_archive.clone();
        let tx = self.bg_tx.clone();

        std::thread::spawn(move || {
            let result = if let Some(zp) = zip_archive {
                read_zip_entries(&zp)
            } else {
                match view_mode {
                    ViewMode::Standard => {
                        if expanded.is_empty() {
                            read_directory(&path)
                        } else {
                            read_directory_expanded(&path, &expanded, show_hidden, sort_col, sort_order)
                        }
                    }
                    ViewMode::FlatView => read_directory_flat(&path, 5000),
                }
            };
            let _ = tx.send(BgEvent::DirEntriesReady {
                pane: side,
                tab_id,
                gen_id,
                result,
            });
        });
    }

    fn navigate_pane(&mut self, side: PaneSide, target: PathBuf, push_history: bool) {
        if !target.exists() {
            self.set_status(format!("路径不存在: {}", target.display()), true);
            return;
        }
        let tab = self.pane_mut(side).tab_mut();
        tab.zip_archive = None;
        tab.collection_name = None;
        tab.expanded_inline.clear();
        if push_history && tab.path != target {
            let old = tab.path.clone();
            tab.history_back.push(old);
            tab.history_forward.clear();
        }
        tab.path = target.clone();
        tab.address_input = target.to_string_lossy().to_string();
        tab.selected.clear();
        tab.last_clicked_idx = None;
        self.spawn_load_pane_tab(side);

        match side {
            PaneSide::Left => self.config.last_left_path = Some(target),
            PaneSide::Right => self.config.last_right_path = Some(target),
        }
        save_config(&self.config);
    }

    fn enter_zip_archive(&mut self, side: PaneSide, zip_path: PathBuf) {
        let tab = self.pane_mut(side).tab_mut();
        let old = tab.path.clone();
        tab.history_back.push(old);
        tab.history_forward.clear();
        tab.zip_archive = Some(zip_path.clone());
        tab.address_input = zip_path.to_string_lossy().to_string();
        tab.entries.clear();
        tab.filtered_indices.clear();
        tab.selected.clear();
        tab.last_clicked_idx = None;
        let tab_id = tab.id;
        let tx = self.bg_tx.clone();
        let zp = zip_path.clone();
        std::thread::spawn(move || {
            let result = read_zip_entries(&zp);
            let _ = tx.send(BgEvent::ZipEntriesReady {
                pane: side,
                tab_id,
                zip_path: zp,
                result,
            });
        });
        self.set_status(format!("正在后台读取压缩包: {} ...", zip_path.display()), false);
    }

    fn refresh_pane(&mut self, side: PaneSide) {
        self.spawn_load_pane_tab(side);
        self.tree_cache.clear();
    }

    fn open_new_tab(&mut self, side: PaneSide, path: PathBuf) {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let mut tab = TabState::new(id, path);
        Self::load_tab_entries(&mut tab, self.config.show_hidden);
        let pane = self.pane_mut(side);
        pane.tabs.push(tab);
        pane.active_tab = pane.tabs.len() - 1;
    }

    fn open_collection(&mut self, side: PaneSide, name: String) {
        let paths = self.config.collections.get(&name).cloned().unwrap_or_default();
        let show_hidden = self.config.show_hidden;
        let tab = self.pane_mut(side).tab_mut();
        tab.zip_archive = None;
        tab.expanded_inline.clear();
        tab.collection_name = Some(name.clone());
        tab.entries = read_collection_entries(&paths);
        tab.selected.clear();
        tab.apply_sort_and_filter(show_hidden);
        let count = tab.entries.len();
        self.set_status(format!("已打开集合 [{}] ({} 项)", name, count), false);
    }

    fn add_selected_to_collection(&mut self, side: PaneSide, col_name: &str) {
        let items: Vec<PathBuf> = self.pane(side).tab().selected.iter().cloned().collect();
        if items.is_empty() {
            self.set_status("请先选择要加入集合的文件", true);
            return;
        }
        let slot = self
            .config
            .collections
            .entry(col_name.to_string())
            .or_default();
        let mut added = 0usize;
        for p in items {
            if !slot.contains(&p) {
                slot.push(p);
                added += 1;
            }
        }
        save_config(&self.config);
        self.set_status(format!("已将 {} 项加入集合 [{}]", added, col_name), false);
    }

    fn trigger_duplicate_finder(&mut self) {
        let root = self.pane(self.active_pane).tab().path.clone();
        self.bg_gen += 1;
        let gen_id = self.bg_gen;
        let tx = self.bg_tx.clone();
        let r = root.clone();
        std::thread::spawn(move || {
            let groups = find_duplicates(&r, 1);
            let _ = tx.send(BgEvent::DuplicatesReady { gen_id, groups });
        });
        self.modal = ModalState::DuplicateFinder {
            root,
            groups: Vec::new(),
            scanning: true,
            gen_id,
        };
    }

    fn trigger_instant_search(&mut self) {
        let scope = self.pane(self.active_pane).tab().path.clone();
        self.modal_needs_focus = true;
        self.bg_gen += 1;
        let gen_id = self.bg_gen;
        self.modal = ModalState::InstantSearch {
            query: String::new(),
            scope,
            used_everything: false,
            hits: Vec::new(),
            searching: false,
            gen_id,
        };
    }

    fn close_tab(&mut self, side: PaneSide, idx: usize) {
        let pane = self.pane_mut(side);
        if pane.tabs.len() <= 1 {
            return;
        }
        if pane.tabs.get(idx).is_some_and(|t| t.locked) {
            self.set_status("该标签已锁定，请先右键解锁后再关闭", true);
            return;
        }
        pane.tabs.remove(idx);
        if pane.active_tab >= pane.tabs.len() {
            pane.active_tab = pane.tabs.len() - 1;
        }
    }

    fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_message = msg.into();
        self.status_is_error = is_error;
    }

    fn trigger_copy_or_move(&mut self, is_move: bool) {
        let src_side = self.active_pane;
        let dst_side = Self::opposite(src_side);
        let items: Vec<PathBuf> = self.pane(src_side).tab().selected.iter().cloned().collect();
        if items.is_empty() {
            self.set_status("请先选择要操作的文件或文件夹", true);
            return;
        }
        let dest_dir = self.pane(dst_side).tab().path.clone();
        if !self.config.dual_pane {
            self.set_status("单栏模式下请切换至双栏模式指定目标目录", true);
            return;
        }
        let tx = self.op_tx.clone();
        self.op_ctrl = OpControl::new();
        spawn_copy_or_move(items, dest_dir, is_move, tx, self.op_ctrl.clone());
    }

    fn trigger_new_folder(&mut self) {
        self.modal_needs_focus = true;
        self.modal = ModalState::NewFolder {
            pane: self.active_pane,
            name: "新建文件夹".into(),
        };
    }

    fn trigger_rename(&mut self) {
        let side = self.active_pane;
        let selected = self.pane(side).tab().selected_entries();
        if selected.len() == 1 {
            let entry = &selected[0];
            self.modal_needs_focus = true;
            self.modal = ModalState::Rename {
                pane: side,
                target: entry.path.clone(),
                new_name: entry.name.clone(),
            };
        } else if selected.len() > 1 {
            self.trigger_batch_rename();
        } else {
            self.set_status("请先选择要重命名的项目", true);
        }
    }

    fn trigger_batch_rename(&mut self) {
        let side = self.active_pane;
        let mut entries = self.pane(side).tab().selected_entries();
        if entries.is_empty() {
            let tab = self.pane(side).tab();
            entries = tab
                .filtered_indices
                .iter()
                .map(|&i| tab.entries[i].clone())
                .collect();
        }
        if entries.is_empty() {
            self.set_status("当前列表没有可批量重命名的项目", true);
            return;
        }
        entries.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        self.modal = ModalState::BatchRename {
            pane: side,
            entries,
            rule: BatchRenameRule::default(),
        };
    }

    fn trigger_delete(&mut self) {
        let side = self.active_pane;
        let items: Vec<PathBuf> = self.pane(side).tab().selected.iter().cloned().collect();
        if items.is_empty() {
            self.set_status("请先选择要删除的项目", true);
            return;
        }
        self.modal = ModalState::DeleteConfirm {
            items,
            use_recycle_bin: true,
        };
    }

    fn trigger_properties(&mut self) {
        let selected = self.pane(self.active_pane).tab().selected_entries();
        let Some(entry) = selected.into_iter().next() else {
            self.set_status("请先选择一个项目查看属性", true);
            return;
        };
        if entry.is_dir {
            let target = entry.path.clone();
            let tx = self.bg_tx.clone();
            std::thread::spawn(move || {
                let mut dirs = 0usize;
                let mut files = 0usize;
                let mut total_bytes = 0u64;
                for e in walkdir::WalkDir::new(&target)
                    .min_depth(1)
                    .follow_links(false)
                    .into_iter()
                    .flatten()
                {
                    if let Ok(m) = e.metadata() {
                        if m.is_dir() {
                            dirs += 1;
                        } else {
                            files += 1;
                            total_bytes += m.len();
                        }
                    }
                }
                let _ = tx.send(BgEvent::PropsStatsReady {
                    target,
                    dirs,
                    files,
                    total_bytes,
                });
            });
        }
        self.modal = ModalState::Properties {
            entry,
            folder_stats: None,
        };
    }

    fn trigger_sync_compare(&mut self) {
        let left_dir = self.left.tab().path.clone();
        let right_dir = self.right.tab().path.clone();
        let items = sync_compare_dirs(&left_dir, &right_dir);
        self.modal = ModalState::SyncCompare {
            left_dir,
            right_dir,
            items,
            show_same: false,
        };
    }

    fn trigger_archive_zip(&mut self) {
        let side = self.active_pane;
        let items: Vec<PathBuf> = self.pane(side).tab().selected.iter().cloned().collect();
        if items.is_empty() {
            self.set_status("请先选择要打包的文件或文件夹", true);
            return;
        }
        let base_name = if items.len() == 1 {
            items[0]
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "archive".into())
        } else {
            self.pane(side).tab().title().replace(['(', ')', ':', ' '], "")
        };
        let zip_name = format!("{}.zip", base_name);
        let zip_path = crate::fs_ops::unique_target_path(&self.pane(side).tab().path, &zip_name);
        let tx = self.op_tx.clone();
        spawn_archive_zip(items, zip_path, tx);
    }

    fn move_cursor(&mut self, delta: isize, extend: bool) {
        let side = self.active_pane;
        let tab = self.pane_mut(side).tab_mut();
        let len = tab.filtered_indices.len();
        if len == 0 {
            return;
        }
        let current = tab.last_clicked_idx.unwrap_or(0).min(len - 1);
        let next = (current as isize + delta).clamp(0, len as isize - 1) as usize;
        if !extend {
            tab.selected.clear();
        }
        let ei = tab.filtered_indices[next];
        let p = tab.entries[ei].path.clone();
        tab.selected.insert(p);
        tab.last_clicked_idx = Some(next);
    }

    fn cached_disk_space(&mut self, path: &Path) -> Option<(u64, u64)> {
        let ps = path.to_string_lossy();
        let key = if ps.len() >= 2 && ps.as_bytes()[1] == b':' {
            format!("{}:\\", ps.chars().next().unwrap_or('C').to_ascii_uppercase())
        } else {
            return None;
        };
        if let Some(&val) = self.disk_space_cache.get(&key) {
            return Some(val);
        }
        if let Some(val) = get_disk_space(Path::new(&key)) {
            self.disk_space_cache.insert(key, val);
            return Some(val);
        }
        None
    }

    fn toggle_flat_view(&mut self) {
        let side = self.active_pane;
        let tab = self.pane_mut(side).tab_mut();
        tab.view_mode = match tab.view_mode {
            ViewMode::Standard => ViewMode::FlatView,
            ViewMode::FlatView => ViewMode::Standard,
        };
        let mode_name = match tab.view_mode {
            ViewMode::Standard => "标准视图",
            ViewMode::FlatView => "平铺视图 (Flat View · 异步加载)",
        };
        self.spawn_load_pane_tab(side);
        self.set_status(format!("已切换至 {}", mode_name), false);
    }

    fn calc_selected_folder_sizes(&mut self) {
        let side = self.active_pane;
        let tab = self.pane(side).tab();
        let tab_id = tab.id;
        let selected = &tab.selected;
        let targets: Vec<PathBuf> = tab
            .entries
            .iter()
            .filter(|e| e.is_dir && (selected.is_empty() || selected.contains(&e.path)))
            .map(|e| e.path.clone())
            .collect();
        if targets.is_empty() {
            return;
        }
        let n = targets.len();
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let sizes: Vec<(PathBuf, u64)> = targets
                .into_iter()
                .map(|p| {
                    let sz = calc_folder_size(&p);
                    (p, sz)
                })
                .collect();
            let _ = tx.send(BgEvent::FolderSizesReady {
                pane: side,
                tab_id,
                sizes,
            });
        });
        self.set_status(format!("正在后台计算 {} 个文件夹大小...", n), false);
    }

    fn poll_bg_events(&mut self, ctx: &Context) {
        while let Ok(ev) = self.bg_rx.try_recv() {
            match ev {
                BgEvent::DirEntriesReady {
                    pane,
                    tab_id,
                    gen_id,
                    result,
                } => {
                    let show_hidden = self.config.show_hidden;
                    if let Some(tab) = self.pane_mut(pane).tabs.iter_mut().find(|t| t.id == tab_id) {
                        if tab.dir_gen == gen_id {
                            tab.loading_dir = false;
                            match result {
                                Ok(entries) => {
                                    tab.entries = entries;
                                    tab.selected.retain(|p| tab.entries.iter().any(|e| &e.path == p));
                                    tab.apply_sort_and_filter(show_hidden);
                                    tab.error_msg = None;
                                }
                                Err(err) => {
                                    tab.entries.clear();
                                    tab.filtered_indices.clear();
                                    tab.error_msg = Some(err);
                                }
                            }
                        }
                    }
                }
                BgEvent::ThumbReady { path, rgba } => {
                    self.thumb_pending.remove(&path);
                    if self.thumb_cache.len() > 400 {
                        self.thumb_cache.clear();
                    }
                    let handle = rgba.map(|(w, h, bytes)| {
                        let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &bytes);
                        ctx.load_texture(
                            format!("thumb_{}", path.display()),
                            img,
                            egui::TextureOptions::LINEAR,
                        )
                    });
                    self.thumb_cache.insert(path, handle);
                }
                BgEvent::DuplicatesReady { gen_id, groups } => {
                    if let ModalState::DuplicateFinder {
                        root,
                        gen_id: cur_gen,
                        ..
                    } = &self.modal
                    {
                        if *cur_gen == gen_id {
                            self.modal = ModalState::DuplicateFinder {
                                root: root.clone(),
                                groups,
                                scanning: false,
                                gen_id,
                            };
                        }
                    }
                }
                BgEvent::SearchReady {
                    gen_id,
                    used_everything,
                    hits,
                } => {
                    if let ModalState::InstantSearch {
                        query,
                        scope,
                        gen_id: cur_gen,
                        ..
                    } = &self.modal
                    {
                        if *cur_gen == gen_id {
                            self.modal = ModalState::InstantSearch {
                                query: query.clone(),
                                scope: scope.clone(),
                                used_everything,
                                hits,
                                searching: false,
                                gen_id,
                            };
                        }
                    }
                }
                BgEvent::FolderSizesReady {
                    pane,
                    tab_id,
                    sizes,
                } => {
                    let show_hidden = self.config.show_hidden;
                    let count = sizes.len();
                    if let Some(tab) = self.pane_mut(pane).tabs.iter_mut().find(|t| t.id == tab_id) {
                        for (p, sz) in sizes {
                            if let Some(e) = tab.entries.iter_mut().find(|e| e.path == p) {
                                e.size = sz;
                                e.folder_size_computed = true;
                            }
                        }
                        tab.apply_sort_and_filter(show_hidden);
                    }
                    self.set_status(format!("后台计算完成: {} 个文件夹", count), false);
                }
                BgEvent::PropsStatsReady {
                    target,
                    dirs,
                    files,
                    total_bytes,
                } => {
                    if let ModalState::Properties {
                        entry,
                        folder_stats,
                    } = &mut self.modal
                    {
                        if entry.path == target {
                            *folder_stats = Some((dirs, files, total_bytes));
                        }
                    }
                }
                BgEvent::ZipEntriesReady {
                    pane,
                    tab_id,
                    zip_path,
                    result,
                } => {
                    let show_hidden = self.config.show_hidden;
                    if let Some(tab) = self.pane_mut(pane).tabs.iter_mut().find(|t| t.id == tab_id) {
                        if tab.zip_archive.as_ref() == Some(&zip_path) {
                            match result {
                                Ok(entries) => {
                                    tab.entries = entries;
                                    tab.apply_sort_and_filter(show_hidden);
                                    self.set_status(
                                        format!("已打开压缩包: {}", zip_path.display()),
                                        false,
                                    );
                                }
                                Err(e) => {
                                    tab.error_msg = Some(e.clone());
                                    self.set_status(format!("读取压缩包失败: {}", e), true);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn poll_op_events(&mut self) {
        while let Ok(ev) = self.op_rx.try_recv() {
            match ev {
                OpEvent::Progress {
                    label,
                    current,
                    total,
                    current_file,
                } => {
                    self.active_op = Some(ActiveOpProgress {
                        label,
                        current,
                        total,
                        current_file,
                    });
                }
                OpEvent::Done {
                    summary,
                    refresh_left,
                    refresh_right,
                    error,
                } => {
                    self.active_op = None;
                    self.disk_space_cache.clear();
                    if refresh_left {
                        self.refresh_pane(PaneSide::Left);
                    }
                    if refresh_right {
                        self.refresh_pane(PaneSide::Right);
                    }
                    if let Some(err) = error {
                        self.set_status(format!("{} (错误: {})", summary, err), true);
                    } else {
                        self.set_status(summary, false);
                    }
                }
            }
        }
    }

    fn update_preview_if_needed(&mut self, ctx: &Context) {
        if !self.config.show_preview {
            return;
        }
        let target = {
            let tab = self.pane(self.active_pane).tab();
            if tab.selected.len() == 1 {
                tab.selected.iter().next().cloned()
            } else {
                None
            }
        };

        if target == self.last_preview_path {
            return;
        }
        self.last_preview_path = target.clone();
        self.preview_texture = None;

        if let Some(path) = target {
            let data = load_preview(&path);
            if matches!(data.kind, PreviewKind::Image { .. }) {
                if let Ok(img) = image::open(&path) {
                    let thumb = img.thumbnail(600, 600).to_rgba8();
                    let size = [thumb.width() as usize, thumb.height() as usize];
                    let color_img = egui::ColorImage::from_rgba_unmultiplied(size, thumb.as_raw());
                    let handle = ctx.load_texture(
                        format!("preview_{}", path.display()),
                        color_img,
                        egui::TextureOptions::LINEAR,
                    );
                    self.preview_texture = Some((path.clone(), handle));
                }
            }
            self.preview_data = Some(data);
        } else {
            self.preview_data = None;
        }
    }

    fn handle_shortcuts(&mut self, ctx: &Context) {
        if !matches!(self.modal, ModalState::None) {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.modal = ModalState::None;
            }
            return;
        }
        let typing = ctx.wants_keyboard_input();

        let (ctrl, shift, alt) = ctx.input(|i| {
            (
                i.modifiers.ctrl || i.modifiers.command,
                i.modifiers.shift,
                i.modifiers.alt,
            )
        });

        // Mouse side buttons (Extra1 = Back, Extra2 = Forward)
        if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1)) {
            let side = self.active_pane;
            if let Some(prev) = self.pane_mut(side).tab_mut().history_back.pop() {
                let cur = self.pane(side).tab().path.clone();
                self.pane_mut(side).tab_mut().history_forward.push(cur);
                self.navigate_pane(side, prev, false);
            }
        } else if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra2)) {
            let side = self.active_pane;
            if let Some(next) = self.pane_mut(side).tab_mut().history_forward.pop() {
                let cur = self.pane(side).tab().path.clone();
                self.pane_mut(side).tab_mut().history_back.push(cur);
                self.navigate_pane(side, next, false);
            }
        }

        if ctx.input(|i| i.key_pressed(Key::F1)) {
            self.modal = ModalState::Help;
        } else if ctx.input(|i| i.key_pressed(Key::F2)) && !typing {
            self.trigger_rename();
        } else if ctx.input(|i| i.key_pressed(Key::F5)) {
            self.trigger_copy_or_move(false);
        } else if ctx.input(|i| i.key_pressed(Key::F6)) {
            self.trigger_copy_or_move(true);
        } else if ctx.input(|i| i.key_pressed(Key::F7)) {
            self.trigger_new_folder();
        } else if ctx.input(|i| i.key_pressed(Key::F8))
            || (!typing && ctx.input(|i| i.key_pressed(Key::Delete)))
        {
            self.trigger_delete();
        } else if ctrl && ctx.input(|i| i.key_pressed(Key::T)) {
            let p = self.pane(self.active_pane).tab().path.clone();
            self.open_new_tab(self.active_pane, p);
        } else if ctrl && ctx.input(|i| i.key_pressed(Key::W)) {
            let idx = self.pane(self.active_pane).active_tab;
            self.close_tab(self.active_pane, idx);
        } else if ctrl && ctx.input(|i| i.key_pressed(Key::L)) {
            self.editing_address = Some(self.active_pane);
            self.focus_address_bar = Some(self.active_pane);
        } else if ctrl && shift && ctx.input(|i| i.key_pressed(Key::F)) {
            self.trigger_instant_search();
        } else if ctrl && shift && ctx.input(|i| i.key_pressed(Key::D)) {
            self.trigger_duplicate_finder();
        } else if ctrl && ctx.input(|i| i.key_pressed(Key::F)) {
            self.focus_filter_bar = Some(self.active_pane);
        } else if ctrl && ctx.input(|i| i.key_pressed(Key::B)) {
            self.toggle_flat_view();
        } else if ctrl && ctx.input(|i| i.key_pressed(Key::P)) {
            self.config.show_preview = !self.config.show_preview;
            save_config(&self.config);
        } else if ctrl && ctx.input(|i| i.key_pressed(Key::R)) && !shift {
            self.trigger_batch_rename();
        } else if ctrl && ctx.input(|i| i.key_pressed(Key::S)) {
            self.trigger_sync_compare();
        } else if ctrl && ctx.input(|i| i.key_pressed(Key::D)) {
            let cur = self.pane(self.active_pane).tab().path.clone();
            if !self.config.favorites.contains(&cur) {
                self.config.favorites.push(cur.clone());
                save_config(&self.config);
                self.set_status(format!("已加入收藏夹: {}", cur.display()), false);
            }
        } else if ctrl && ctx.input(|i| i.key_pressed(Key::E)) {
            let cur = self.pane(self.active_pane).tab().path.clone();
            open_terminal_at(&cur);
        } else if ctrl && !shift && !typing && ctx.input(|i| i.key_pressed(Key::C)) {
            let items: Vec<PathBuf> = self
                .pane(self.active_pane)
                .tab()
                .selected
                .iter()
                .cloned()
                .collect();
            if !items.is_empty() {
                let n = items.len();
                self.clipboard = Some((items, false));
                self.set_status(format!("已复制 {} 项到剪贴板 (Ctrl+V 粘贴)", n), false);
            }
        } else if ctrl && !shift && !typing && ctx.input(|i| i.key_pressed(Key::X)) {
            let items: Vec<PathBuf> = self
                .pane(self.active_pane)
                .tab()
                .selected
                .iter()
                .cloned()
                .collect();
            if !items.is_empty() {
                let n = items.len();
                self.clipboard = Some((items, true));
                self.set_status(format!("已剪切 {} 项到剪贴板 (Ctrl+V 粘贴)", n), false);
            }
        } else if ctrl && !shift && !typing && ctx.input(|i| i.key_pressed(Key::V)) {
            if let Some((items, is_cut)) = self.clipboard.clone() {
                let dest_dir = self.pane(self.active_pane).tab().path.clone();
                let tx = self.op_tx.clone();
                self.op_ctrl = OpControl::new();
                spawn_copy_or_move(items, dest_dir, is_cut, tx, self.op_ctrl.clone());
                if is_cut {
                    self.clipboard = None;
                }
            }
        } else if ctrl && shift && ctx.input(|i| i.key_pressed(Key::C)) {
            let paths: Vec<String> = self
                .pane(self.active_pane)
                .tab()
                .selected_entries()
                .into_iter()
                .map(|e| e.path.to_string_lossy().to_string())
                .collect();
            if !paths.is_empty() {
                ctx.copy_text(paths.join("\n"));
                self.set_status(format!("已复制 {} 条完整路径", paths.len()), false);
            }
        } else if alt && ctx.input(|i| i.key_pressed(Key::Enter)) {
            self.trigger_properties();
        } else if !typing && ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
            self.move_cursor(1, shift);
        } else if !typing && ctx.input(|i| i.key_pressed(Key::ArrowUp)) {
            self.move_cursor(-1, shift);
        } else if !typing && ctx.input(|i| i.key_pressed(Key::Home)) {
            self.move_cursor(-100_000, shift);
        } else if !typing && ctx.input(|i| i.key_pressed(Key::End)) {
            self.move_cursor(100_000, shift);
        } else if ctrl && ctx.input(|i| i.key_pressed(Key::H)) {
            self.config.show_hidden = !self.config.show_hidden;
            self.refresh_pane(PaneSide::Left);
            self.refresh_pane(PaneSide::Right);
            save_config(&self.config);
        } else if ctrl && ctx.input(|i| i.key_pressed(Key::A)) && !typing {
            let tab = self.pane_mut(self.active_pane).tab_mut();
            let all: HashSet<PathBuf> = tab
                .filtered_indices
                .iter()
                .map(|&idx| tab.entries[idx].path.clone())
                .collect();
            tab.selected = all;
        } else if !typing && ctx.input(|i| i.key_pressed(Key::Tab)) {
            if self.config.dual_pane {
                self.active_pane = Self::opposite(self.active_pane);
            }
        } else if !typing && ctx.input(|i| i.key_pressed(Key::Backspace)) {
            if let Some(parent) = self.pane(self.active_pane).tab().path.parent() {
                self.navigate_pane(self.active_pane, parent.to_path_buf(), true);
            }
        } else if !typing && ctx.input(|i| i.key_pressed(Key::Space)) {
            self.calc_selected_folder_sizes();
        } else if !typing && ctx.input(|i| i.key_pressed(Key::Enter)) {
            let selected = self.pane(self.active_pane).tab().selected_entries();
            if selected.len() == 1 {
                let entry = &selected[0];
                if entry.is_dir {
                    self.navigate_pane(self.active_pane, entry.path.clone(), true);
                } else {
                    let _ = open::that(&entry.path);
                }
            }
        }
    }

    fn render_toolbar(&mut self, ui: &mut Ui, p: &ThemePalette) {
        ui.horizontal_wrapped(|ui| {
            // Flush-left flat DOpus operations toolbar (zero extra branding clutter)

            if tool_button(ui, ToolIcon::Copy, "复制 (F5)", false, p.text_primary, p.bg_row_selected, p.border_subtle)
                .on_hover_text("复制到对侧面板 (F5)")
                .clicked()
            {
                self.trigger_copy_or_move(false);
            }
            if tool_button(ui, ToolIcon::Move, "移动 (F6)", false, p.text_primary, p.bg_row_selected, p.border_subtle)
                .on_hover_text("移动到对侧面板 (F6)")
                .clicked()
            {
                self.trigger_copy_or_move(true);
            }
            if tool_button(ui, ToolIcon::NewFolder, "新建目录", false, p.text_primary, p.bg_row_selected, p.border_subtle)
                .on_hover_text("新建文件夹 (F7)")
                .clicked()
            {
                self.trigger_new_folder();
            }
            if tool_button(ui, ToolIcon::Rename, "重命名", false, p.text_primary, p.bg_row_selected, p.border_subtle)
                .on_hover_text("重命名 (F2)")
                .clicked()
            {
                self.trigger_rename();
            }
            if tool_button(ui, ToolIcon::BatchRename, "批量重命名", false, p.text_primary, p.bg_row_selected, p.border_subtle)
                .on_hover_text("支持正则的批量重命名 (Ctrl+R)")
                .clicked()
            {
                self.trigger_batch_rename();
            }
            if tool_button(ui, ToolIcon::Delete, "删除", false, p.text_primary, p.bg_row_selected, p.border_subtle)
                .on_hover_text("移至回收站 / 删除 (F8)")
                .clicked()
            {
                self.trigger_delete();
            }
            if tool_button(ui, ToolIcon::Zip, "打包ZIP", false, p.text_primary, p.bg_row_selected, p.border_subtle)
                .on_hover_text("将所选项压缩为 ZIP")
                .clicked()
            {
                self.trigger_archive_zip();
            }
            if tool_button(ui, ToolIcon::Info, "属性", false, p.text_primary, p.bg_row_selected, p.border_subtle)
                .on_hover_text("查看所选项属性 (Alt+Enter)")
                .clicked()
            {
                self.trigger_properties();
            }

            ui.separator();

            if tool_button(ui, ToolIcon::Sync, "同步对比", false, p.text_primary, p.bg_row_selected, p.border_subtle)
                .on_hover_text("对比左右两侧目录差异 (Ctrl+S)")
                .clicked()
            {
                self.trigger_sync_compare();
            }

            let flat_active = self.pane(self.active_pane).tab().view_mode == ViewMode::FlatView;
            if tool_button(ui, ToolIcon::FlatView, "平铺视图", flat_active, p.text_primary, p.bg_row_selected, p.border_subtle)
                .on_hover_text("Flat View 递归展开子目录文件 (Ctrl+B)")
                .clicked()
            {
                self.toggle_flat_view();
            }

            if tool_button(ui, ToolIcon::CalcSize, "目录大小", false, p.text_primary, p.bg_row_selected, p.border_subtle)
                .on_hover_text("计算所选或全部目录大小 (Space)")
                .clicked()
            {
                self.calc_selected_folder_sizes();
            }

            if tool_button(ui, ToolIcon::Refresh, "刷新", false, p.text_primary, p.bg_row_selected, p.border_subtle)
                .on_hover_text("刷新双栏")
                .clicked()
            {
                self.disk_space_cache.clear();
                self.refresh_pane(PaneSide::Left);
                self.refresh_pane(PaneSide::Right);
                self.drives = list_drives();
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("?").on_hover_text("快捷键帮助 (F1)").clicked() {
                    self.modal = ModalState::Help;
                }
                let theme_label = if self.config.dark_mode { "浅色" } else { "深色" };
                if ui.button(theme_label).on_hover_text("切换深浅色主题").clicked() {
                    self.config.dark_mode = !self.config.dark_mode;
                    save_config(&self.config);
                }
                let toggle_btn = |ui: &mut Ui, label: &str, active: bool| -> egui::Response {
                    let fg = if active { egui::Color32::WHITE } else { p.text_primary };
                    ui.add(
                        egui::Button::new(RichText::new(label).small().color(fg))
                            .fill(if active { p.bg_row_selected } else { p.bg_button })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if active { p.border_active } else { p.border_subtle },
                            )),
                    )
                };
                if toggle_btn(ui, "隐藏", self.config.show_hidden)
                    .on_hover_text("显示隐藏和系统文件 (Ctrl+H)")
                    .clicked()
                {
                    self.config.show_hidden = !self.config.show_hidden;
                    self.refresh_pane(PaneSide::Left);
                    self.refresh_pane(PaneSide::Right);
                    save_config(&self.config);
                }
                if toggle_btn(ui, "预览", self.config.show_preview)
                    .on_hover_text("显示右侧预览窗格 (Ctrl+P)")
                    .clicked()
                {
                    self.config.show_preview = !self.config.show_preview;
                    save_config(&self.config);
                }
                if toggle_btn(ui, "双栏", self.config.dual_pane)
                    .on_hover_text("切换单栏/双栏模式")
                    .clicked()
                {
                    self.config.dual_pane = !self.config.dual_pane;
                    save_config(&self.config);
                }
                if toggle_btn(ui, "目录树", self.config.show_tree)
                    .on_hover_text("显示左侧导航树")
                    .clicked()
                {
                    self.config.show_tree = !self.config.show_tree;
                    save_config(&self.config);
                }
                let thumb_active =
                    self.pane(self.active_pane).tab().display_mode == DisplayMode::Thumbnails;
                if toggle_btn(ui, "缩略图", thumb_active)
                    .on_hover_text("切换列表视图 / 缩略图网格视图")
                    .clicked()
                {
                    let tab = self.pane_mut(self.active_pane).tab_mut();
                    tab.display_mode = match tab.display_mode {
                        DisplayMode::Details => DisplayMode::Thumbnails,
                        DisplayMode::Thumbnails => DisplayMode::Details,
                    };
                }
            });
        });

        // Second row: Favorites Bar (Directory Opus style with hover pill, middle-click new tab, right-click remove)
        let mut fav_nav: Option<PathBuf> = None;
        let mut fav_new_tab: Option<PathBuf> = None;
        let mut fav_remove: Option<usize> = None;
        let mut add_fav = false;
        let active_dir = self.pane(self.active_pane).tab().path.clone();
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (idx, fav) in self.config.favorites.iter().enumerate() {
                let name = fav
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| fav.to_string_lossy().trim_end_matches('\\').to_string());
                let is_here = active_dir == *fav;
                let galley = ui.painter().layout_no_wrap(
                    name,
                    egui::FontId::proportional(12.0),
                    p.text_primary,
                );
                let sz = Vec2::new(galley.size().x + 26.0, 21.0);
                let (rect, resp) = ui.allocate_exact_size(sz, Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(
                        rect,
                        2.0,
                        egui::Color32::from_rgba_unmultiplied(0x00, 0x87, 0xe1, 0x55),
                    );
                    ui.painter().rect_stroke(
                        rect,
                        2.0,
                        Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(0x22, 0xa9, 0xff, 0xc0)),
                        egui::StrokeKind::Inside,
                    );
                } else if is_here {
                    ui.painter().rect_filled(
                        rect,
                        2.0,
                        egui::Color32::from_rgba_unmultiplied(0x00, 0x51, 0xa2, 0x88),
                    );
                }
                let icon_rect = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 5.0, rect.center().y - 6.0),
                    Vec2::new(14.0, 12.0),
                );
                let mut icon_ui = ui.new_child(egui::UiBuilder::new().max_rect(icon_rect));
                draw_folder_icon(&mut icon_ui, egui::Color32::from_rgb(0xf6, 0xc9, 0x45));
                ui.painter().galley(
                    egui::pos2(rect.left() + 22.0, rect.center().y - galley.size().y * 0.5),
                    galley,
                    p.text_primary,
                );
                let resp = resp.on_hover_text(format!("{}\n(中键新标签打开 · 右键移除)", fav.to_string_lossy()));
                if resp.clicked() {
                    fav_nav = Some(fav.clone());
                }
                if resp.middle_clicked() {
                    fav_new_tab = Some(fav.clone());
                }
                resp.context_menu(|ui| {
                    if ui.button("在新标签页打开").clicked() {
                        fav_new_tab = Some(fav.clone());
                        ui.close_menu();
                    }
                    if ui.button("移除此收藏").clicked() {
                        fav_remove = Some(idx);
                        ui.close_menu();
                    }
                });
            }
            for drive in &self.drives {
                let label = drive.to_string_lossy().trim_end_matches('\\').to_string();
                let dcol = p.entry_color(drive, &label, true, "", self.config.dark_mode);
                let is_here = active_dir == *drive;
                let galley = ui.painter().layout_no_wrap(
                    label,
                    egui::FontId::proportional(12.0),
                    p.text_primary,
                );
                let sz = Vec2::new(galley.size().x + 26.0, 21.0);
                let (rect, resp) = ui.allocate_exact_size(sz, Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(
                        rect,
                        2.0,
                        egui::Color32::from_rgba_unmultiplied(0x00, 0x87, 0xe1, 0x55),
                    );
                    ui.painter().rect_stroke(
                        rect,
                        2.0,
                        Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(0x22, 0xa9, 0xff, 0xc0)),
                        egui::StrokeKind::Inside,
                    );
                } else if is_here {
                    ui.painter().rect_filled(
                        rect,
                        2.0,
                        egui::Color32::from_rgba_unmultiplied(0x00, 0x51, 0xa2, 0x88),
                    );
                }
                let icon_rect = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 5.0, rect.center().y - 6.0),
                    Vec2::new(14.0, 12.0),
                );
                let mut icon_ui = ui.new_child(egui::UiBuilder::new().max_rect(icon_rect));
                draw_drive_icon(&mut icon_ui, dcol);
                ui.painter().galley(
                    egui::pos2(rect.left() + 22.0, rect.center().y - galley.size().y * 0.5),
                    galley,
                    p.text_primary,
                );
                let resp = resp.on_hover_text(format!("{}\n(中键新标签打开)", drive.to_string_lossy()));
                if resp.clicked() {
                    fav_nav = Some(drive.clone());
                }
                if resp.middle_clicked() {
                    fav_new_tab = Some(drive.clone());
                }
            }
            if ui
                .small_button("+ 收藏")
                .on_hover_text("收藏当前活动面板目录 (Ctrl+D)")
                .clicked()
            {
                add_fav = true;
            }
        });
        if let Some(idx) = fav_remove {
            self.config.favorites.remove(idx);
            save_config(&self.config);
        }
        if let Some(nt) = fav_new_tab {
            self.open_new_tab(self.active_pane, nt);
        }
        if add_fav {
            let cur = self.pane(self.active_pane).tab().path.clone();
            if !self.config.favorites.contains(&cur) {
                self.config.favorites.push(cur);
                save_config(&self.config);
            }
        }
        if let Some(target) = fav_nav {
            self.navigate_pane(self.active_pane, target, true);
        }
    }

    fn render_sidebar(&mut self, ui: &mut Ui, p: &ThemePalette) {
        let mut nav_target: Option<PathBuf> = None;
        let mut remove_fav: Option<usize> = None;

        ScrollArea::vertical().id_salt("sidebar_scroll").show(ui, |ui| {
            ui.label(RichText::new("驱动器").strong().color(p.text_secondary));
            ui.horizontal_wrapped(|ui| {
                for drive in &self.drives {
                    let label = drive.to_string_lossy().trim_end_matches('\\').to_string();
                    let active = self.pane(self.active_pane).tab().path.starts_with(drive);
                    let dcol = p.entry_color(drive, &label, true, "", self.config.dark_mode);
                    let clicked = ui
                        .horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            draw_drive_icon(ui, dcol);
                            ui.selectable_label(active, label).clicked()
                        })
                        .inner;
                    if clicked {
                        nav_target = Some(drive.clone());
                    }
                }
            });

            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new("收藏夹").strong().color(p.text_secondary));
                if ui
                    .small_button("+ 收藏当前")
                    .on_hover_text("将当前活动面板目录加入收藏")
                    .clicked()
                {
                    let cur = self.pane(self.active_pane).tab().path.clone();
                    if !self.config.favorites.contains(&cur) {
                        self.config.favorites.push(cur);
                        save_config(&self.config);
                    }
                }
            });

            for (i, fav) in self.config.favorites.iter().enumerate() {
                let name = fav
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| fav.to_string_lossy().to_string());
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(
                            self.pane(self.active_pane).tab().path == *fav,
                            format!("★ {}", name),
                        )
                        .on_hover_text(fav.to_string_lossy())
                        .clicked()
                    {
                        nav_target = Some(fav.clone());
                    }
                    if ui.small_button("×").on_hover_text("移除收藏").clicked() {
                        remove_fav = Some(i);
                    }
                });
            }

            ui.separator();
            ui.label(RichText::new("目录树").strong().color(p.text_secondary));

            let drives_clone = self.drives.clone();
            for drive in drives_clone {
                self.render_tree_node(ui, &drive, 0, &mut nav_target, p);
            }
        });

        if let Some(idx) = remove_fav {
            self.config.favorites.remove(idx);
            save_config(&self.config);
        }
        if let Some(path) = nav_target {
            self.navigate_pane(self.active_pane, path, true);
        }
    }

    fn render_tree_node(
        &mut self,
        ui: &mut Ui,
        path: &Path,
        depth: usize,
        nav_target: &mut Option<PathBuf>,
        p: &ThemePalette,
    ) {
        if depth > 6 {
            return;
        }
        let is_expanded = self.expanded_dirs.contains(path);
        let is_current = self.pane(self.active_pane).tab().path == path;
        let label = if depth == 0 {
            path.to_string_lossy().to_string()
        } else {
            path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.to_string_lossy().to_string())
        };

        ui.horizontal(|ui| {
            ui.add_space(depth as f32 * 12.0);
            if draw_chevron(ui, is_expanded, p.text_secondary).clicked() {
                if is_expanded {
                    self.expanded_dirs.remove(path);
                } else {
                    self.expanded_dirs.insert(path.to_path_buf());
                }
            }
            if depth == 0 {
                let dcol = p.entry_color(path, &label, true, "", self.config.dark_mode);
                draw_drive_icon(ui, dcol);
            } else {
                draw_folder_icon(ui, egui::Color32::from_rgb(0xf6, 0xc9, 0x45));
            }
            let text = RichText::new(label.as_str()).color(if is_current {
                p.text_tab_active
            } else {
                p.entry_color(path, &label, true, "", self.config.dark_mode)
            });
            if ui.selectable_label(is_current, text).clicked() {
                *nav_target = Some(path.to_path_buf());
                self.expanded_dirs.insert(path.to_path_buf());
            }
        });

        if is_expanded {
            let subdirs = self
                .tree_cache
                .entry(path.to_path_buf())
                .or_insert_with(|| list_subdirs(path))
                .clone();
            for sub in subdirs.into_iter().take(60) {
                self.render_tree_node(ui, &sub, depth + 1, nav_target, p);
            }
        }
    }

    fn render_pane(&mut self, ui: &mut Ui, side: PaneSide, p: &ThemePalette) {
        let is_active = self.active_pane == side;
        let is_filtered = !self.pane(side).tab().filter_text.trim().is_empty();
        let border_color = if is_active {
            p.border_active
        } else {
            p.accent_dest
        };
        let panel_fill = if is_filtered {
            p.bg_panel_filtered
        } else if is_active {
            p.bg_panel
        } else {
            p.bg_panel_dest
        };

        let frame = egui::Frame::new()
            .fill(panel_fill)
            .stroke(Stroke::new(1.0_f32, border_color))
            .corner_radius(0.0)
            .inner_margin(0.0);

        let mut nav_to: Option<PathBuf> = None;
        let mut go_back = false;
        let mut go_forward = false;
        let mut open_file_path: Option<PathBuf> = None;
        let mut tab_to_close: Option<usize> = None;
        let mut tab_to_add = false;
        let mut switch_tab: Option<usize> = None;
        let mut trigger_rename_target: Option<(PathBuf, String)> = None;
        let mut trigger_delete_single: Option<PathBuf> = None;
        let mut extract_zip_target: Option<PathBuf> = None;
        let mut open_props = false;
        let mut toggle_inline_dir: Option<PathBuf> = None;
        let mut add_to_col_flag = false;
        let mut toggle_lock_tab: Option<usize> = None;
        let mut open_pie_chart = false;
        let mut copy_to_other = false;
        let mut move_to_other = false;
        let mut should_sort_filter = false;
        let mut set_active = false;
        let mut sync_from_other = false;

        frame.show(ui, |ui| {
            // Top: Full-bleed Source/Dest colored Location + Breadcrumb bar (Directory Opus signature!)
            let loc_bg = if is_active {
                p.bg_loc_source
            } else {
                p.bg_loc_dest
            };
            egui::Frame::new()
                .fill(loc_bg)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let nav_fg = p.text_primary;
                        let nav_dim = if self.config.dark_mode {
                            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 95)
                        } else {
                            egui::Color32::from_rgba_unmultiplied(40, 50, 65, 90)
                        };
                        let can_back = !self.pane(side).tab().history_back.is_empty();
                        let can_fwd = !self.pane(side).tab().history_forward.is_empty();
                        ui.spacing_mut().item_spacing.x = 2.0;
                        // Crisp DOpus 13 vector nav icon cluster: Back / Forward / Up / Refresh / Home
                        let draw_nav = |ui: &mut Ui, enabled: bool, tip: &str, draw: &dyn Fn(&egui::Painter, egui::Rect, egui::Color32)| -> bool {
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(19.0, 19.0), Sense::click());
                            if enabled && resp.hovered() {
                                ui.painter().rect_filled(r, 2.0, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 45));
                            }
                            let c = r.center();
                            let _ = c;
                            draw(ui.painter(), r, if enabled { nav_fg } else { nav_dim });
                            let resp = resp.on_hover_text(tip);
                            enabled && resp.clicked()
                        };
                        if draw_nav(ui, can_back, "后退 (Mouse Back)", &|pt, r, col| {
                            let c = r.center();
                            pt.line_segment([egui::pos2(c.x - 4.5, c.y), egui::pos2(c.x + 4.5, c.y)], Stroke::new(1.5_f32, col));
                            pt.line_segment([egui::pos2(c.x - 4.5, c.y), egui::pos2(c.x - 1.0, c.y - 3.5)], Stroke::new(1.5_f32, col));
                            pt.line_segment([egui::pos2(c.x - 4.5, c.y), egui::pos2(c.x - 1.0, c.y + 3.5)], Stroke::new(1.5_f32, col));
                        }) {
                            go_back = true;
                            set_active = true;
                        }
                        if draw_nav(ui, can_fwd, "前进 (Mouse Forward)", &|pt, r, col| {
                            let c = r.center();
                            pt.line_segment([egui::pos2(c.x - 4.5, c.y), egui::pos2(c.x + 4.5, c.y)], Stroke::new(1.5_f32, col));
                            pt.line_segment([egui::pos2(c.x + 4.5, c.y), egui::pos2(c.x + 1.0, c.y - 3.5)], Stroke::new(1.5_f32, col));
                            pt.line_segment([egui::pos2(c.x + 4.5, c.y), egui::pos2(c.x + 1.0, c.y + 3.5)], Stroke::new(1.5_f32, col));
                        }) {
                            go_forward = true;
                            set_active = true;
                        }
                        if draw_nav(ui, true, "上一级 (Backspace)", &|pt, r, col| {
                            let c = r.center();
                            pt.line_segment([egui::pos2(c.x, c.y - 4.5), egui::pos2(c.x, c.y + 4.5)], Stroke::new(1.5_f32, col));
                            pt.line_segment([egui::pos2(c.x, c.y - 4.5), egui::pos2(c.x - 3.5, c.y - 1.0)], Stroke::new(1.5_f32, col));
                            pt.line_segment([egui::pos2(c.x, c.y - 4.5), egui::pos2(c.x + 3.5, c.y - 1.0)], Stroke::new(1.5_f32, col));
                        }) {
                            if let Some(parent) = self.pane(side).tab().path.parent() {
                                nav_to = Some(parent.to_path_buf());
                            }
                            set_active = true;
                        }
                        if draw_nav(ui, true, "刷新", &|pt, r, col| {
                            let c = r.center();
                            pt.circle_stroke(c, 4.0, Stroke::new(1.4_f32, col));
                            pt.add(egui::Shape::convex_polygon(
                                vec![egui::pos2(c.x + 2.0, c.y - 5.2), egui::pos2(c.x + 5.6, c.y - 2.6), egui::pos2(c.x + 2.0, c.y - 0.2)],
                                col,
                                Stroke::NONE,
                            ));
                        }) {
                            self.refresh_pane(side);
                            set_active = true;
                        }
                        if draw_nav(ui, true, "同步对侧路径", &|pt, r, col| {
                            let c = r.center();
                            pt.line_segment([egui::pos2(c.x - 4.5, c.y - 1.8), egui::pos2(c.x + 4.0, c.y - 1.8)], Stroke::new(1.4_f32, col));
                            pt.line_segment([egui::pos2(c.x + 4.0, c.y - 1.8), egui::pos2(c.x + 1.5, c.y - 4.2)], Stroke::new(1.4_f32, col));
                            pt.line_segment([egui::pos2(c.x + 4.5, c.y + 1.8), egui::pos2(c.x - 4.0, c.y + 1.8)], Stroke::new(1.4_f32, col));
                            pt.line_segment([egui::pos2(c.x - 4.0, c.y + 1.8), egui::pos2(c.x - 1.5, c.y + 4.2)], Stroke::new(1.4_f32, col));
                        }) {
                            sync_from_other = true;
                            set_active = true;
                        }
                        ui.add_space(3.0);

                        let is_editing = self.editing_address == Some(side);
                        let filter_non_empty = !self.pane(side).tab().filter_text.is_empty();
                        let show_filter_box = filter_non_empty || self.focus_filter_bar == Some(side);
                        let reserve_right = if show_filter_box { 126.0 } else { 4.0 };
                        let bc_avail = (ui.available_width() - reserve_right).max(90.0);
                        // Authentic Directory Opus 13 sunken path field (adapts to dark & light modes)
                        let path_field_bg = if self.config.dark_mode {
                            egui::Color32::from_rgb(0x00, 0x0a, 0x14)
                        } else {
                            egui::Color32::WHITE
                        };
                        let path_field_border = if self.config.dark_mode {
                            egui::Color32::from_rgb(0x00, 0x81, 0xd7)
                        } else {
                            egui::Color32::from_rgb(0x98, 0xb0, 0xc8)
                        };
                        let cyan_arrow = if self.config.dark_mode {
                            egui::Color32::from_rgb(0x22, 0xa9, 0xff)
                        } else {
                            egui::Color32::from_rgb(0x00, 0x66, 0xcc)
                        };
                        let seg_hover_bg = if self.config.dark_mode {
                            egui::Color32::from_rgba_unmultiplied(0x00, 0x62, 0xb3, 0xaa)
                        } else {
                            egui::Color32::from_rgba_unmultiplied(0x00, 0x78, 0xd4, 0x30)
                        };

                        egui::Frame::new()
                            .fill(path_field_bg)
                            .stroke(Stroke::new(1.0_f32, path_field_border))
                            .inner_margin(egui::Margin::symmetric(5, 2))
                            .show(ui, |ui| {
                                ui.set_min_width(bc_avail);
                                ui.set_max_width(bc_avail);
                                ui.set_height(19.0);
                                if is_editing {
                                    let addr_id = ui.make_persistent_id(format!("addr_{:?}", side));
                                    let resp = ui.add(
                                        TextEdit::singleline(&mut self.pane_mut(side).tab_mut().address_input)
                                            .id(addr_id)
                                            .frame(false)
                                            .desired_width(bc_avail - 8.0)
                                            .hint_text("输入路径后回车..."),
                                    );
                                    if self.focus_address_bar == Some(side) {
                                        resp.request_focus();
                                        self.focus_address_bar = None;
                                    }
                                    if resp.lost_focus() {
                                        if ui.input(|i| i.key_pressed(Key::Enter)) {
                                            let typed = self.pane(side).tab().address_input.trim().to_string();
                                            nav_to = Some(PathBuf::from(typed));
                                        }
                                        self.editing_address = None;
                                    }
                                } else {
                                    let cur_path = self.pane(side).tab().path.clone();
                                    let components = build_breadcrumb_segments(&cur_path);
                                    let seg_count = components.len();
                                    let resp_inner = ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        draw_folder_icon(ui, egui::Color32::from_rgb(0xf6, 0xc9, 0x45));
                                        ui.add_space(2.0);
                                        ScrollArea::horizontal()
                                            .id_salt(format!("bc_{:?}", side))
                                            .scroll_bar_visibility(
                                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                            )
                                            .stick_to_right(true)
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 2.0;
                                                    for (idx, (label, seg_path)) in components.iter().enumerate() {
                                                        if idx > 0 {
                                                            ui.label(
                                                                RichText::new(">")
                                                                    .size(12.0)
                                                                    .strong()
                                                                    .color(cyan_arrow),
                                                            );
                                                        }
                                                        let is_last = idx + 1 == seg_count;
                                                        let text = if is_last {
                                                            RichText::new(label)
                                                                .size(12.0)
                                                                .italics()
                                                                .color(egui::Color32::WHITE)
                                                        } else {
                                                            RichText::new(label)
                                                                .size(12.0)
                                                                .color(egui::Color32::WHITE)
                                                        };
                                                        let galley = ui.painter().layout_no_wrap(
                                                            label.clone(),
                                                            egui::FontId::proportional(12.0),
                                                            p.text_primary,
                                                        );
                                                        let sz = egui::vec2(galley.size().x + 8.0, 17.0);
                                                        let (srect, sresp) = ui.allocate_exact_size(sz, Sense::click());
                                                        if sresp.hovered() {
                                                            ui.painter().rect_filled(srect, 1.5, seg_hover_bg);
                                                            ui.painter().rect_stroke(
                                                                srect,
                                                                1.5,
                                                                Stroke::new(1.0_f32, cyan_arrow),
                                                                egui::StrokeKind::Inside,
                                                            );
                                                        }
                                                        let _ = text;
                                                        ui.painter().galley(
                                                            egui::pos2(srect.left() + 4.0, srect.center().y - galley.size().y * 0.5),
                                                            galley,
                                                            p.text_primary,
                                                        );
                                                        let sresp = sresp.on_hover_text(seg_path.to_string_lossy());
                                                        if sresp.clicked() {
                                                            nav_to = Some(seg_path.clone());
                                                            set_active = true;
                                                        }
                                                    }
                                                });
                                            });
                                        // Clicking empty right side of the dark path field edits path directly (exact DOpus UX!)
                                        let rem_w = ui.available_width();
                                        if rem_w > 6.0 {
                                            let (erect, eresp) = ui.allocate_exact_size(egui::vec2(rem_w, 17.0), Sense::click());
                                            let _ = erect;
                                            if eresp.on_hover_text("点击空白处编辑路径 (Ctrl+L)").clicked() {
                                                self.editing_address = Some(side);
                                                self.focus_address_bar = Some(side);
                                                set_active = true;
                                            }
                                        }
                                    });
                                    let _ = resp_inner;
                                }
                            });

                        if show_filter_box {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if !self.pane(side).tab().filter_text.is_empty() && ui.small_button("×").clicked() {
                                    self.pane_mut(side).tab_mut().filter_text.clear();
                                    should_sort_filter = true;
                                }
                                let filter_id = ui.make_persistent_id(format!("filter_{:?}", side));
                                let f_resp = ui.add(
                                    TextEdit::singleline(&mut self.pane_mut(side).tab_mut().filter_text)
                                        .id(filter_id)
                                        .desired_width(105.0)
                                        .hint_text("过滤 (Ctrl+F)"),
                                );
                                if self.focus_filter_bar == Some(side) {
                                    f_resp.request_focus();
                                    self.focus_filter_bar = None;
                                }
                                if f_resp.changed() {
                                    should_sort_filter = true;
                                }
                                if f_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                                    self.pane_mut(side).tab_mut().filter_text.clear();
                                    should_sort_filter = true;
                                    f_resp.surrender_focus();
                                }
                            });
                        }
                    });
                });

            if let Some(err) = self.pane(side).tab().error_msg.clone() {
                ui.colored_label(p.danger, format!("⚠ {}", err));
            }

            if let Some(zip_path) = self.pane(side).tab().zip_archive.clone() {
                let mut exit_zip = false;
                let mut extract_all = false;
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(0x4a, 0x2e, 0x06))
                    .inner_margin(egui::Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            draw_zip_icon(ui);
                            ui.label(
                                RichText::new(format!(
                                    "正在浏览 ZIP 压缩包: {} (只读)",
                                    zip_path.file_name().unwrap_or_default().to_string_lossy()
                                ))
                                .small()
                                .color(p.text_status),
                            );
                            if ui.small_button("解压全部到对侧").clicked() {
                                extract_all = true;
                            }
                            if ui.small_button("退出 ZIP").clicked() {
                                exit_zip = true;
                            }
                        });
                    });
                if extract_all {
                    let dest_dir = self.pane(Self::opposite(side)).tab().path.clone();
                    spawn_extract_zip(zip_path, dest_dir, self.op_tx.clone());
                } else if exit_zip {
                    let back_dir = self.pane(side).tab().path.clone();
                    self.navigate_pane(side, back_dir, false);
                }
            }

            if self.pane(side).tab().view_mode == ViewMode::FlatView {
                ui.colored_label(
                    p.text_status,
                    "平铺视图 (Flat View) · 显示所有子目录文件",
                );
            }

            if self.pane(side).tab().loading_dir {
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.spinner();
                    ui.label(RichText::new("正在后台加载目录...").small().color(p.text_status));
                });
                ui.ctx().request_repaint();
            }

            // File Table or Thumbnail Grid (reserve exact bottom height for Tabs + Status Bar)
            let avail_h = (ui.available_height() - 64.0).max(120.0);
            let cur_display_mode = self.pane(side).tab().display_mode;
            let show_rel = self.pane(side).tab().view_mode == ViewMode::FlatView;
            let (cur_sort_col, cur_sort_order) = {
                let t = self.pane(side).tab();
                (t.sort_col, t.sort_order)
            };
            let arrow_for = |col: SortColumn| -> &'static str {
                if cur_sort_col == col {
                    match cur_sort_order {
                        SortOrder::Asc => " ▲",
                        SortOrder::Desc => " ▼",
                    }
                } else {
                    ""
                }
            };

            let mut clicked_sort: Option<SortColumn> = None;
            let row_count = self.pane(side).tab().filtered_indices.len();
            let (ctrl_down, shift_down) =
                ui.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));

            let pane_avail_w = ui.available_width();
            let (mut name_w, mut ext_w, mut size_w, mut date_w) = {
                let ps = self.pane(side);
                (ps.col_name_w, ps.col_ext_w, ps.col_size_w, ps.col_date_w)
            };
            // Clamp Name width cleanly if window is narrow, otherwise keep compact DOpus left-anchored columns + trailing blue fill!
            let max_name_w = (pane_avail_w - ext_w - size_w - date_w - 8.0).max(120.0);
            if name_w > max_name_w {
                name_w = max_name_w;
            }
            let trailing_w = (pane_avail_w - name_w - ext_w - size_w - date_w - 8.0).max(0.0);

            if cur_display_mode == DisplayMode::Thumbnails {
                ScrollArea::vertical()
                    .id_salt(format!("thumb_scroll_{:?}", side))
                    .max_height(avail_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let card_w = 118.0_f32;
                        let card_h = 114.0_f32;
                        let cols = ((ui.available_width() / (card_w + 8.0)).floor() as usize).max(1);
                        let rows_n = (row_count + cols - 1) / cols;
                        for r_i in 0..rows_n {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                                for c_i in 0..cols {
                                    let idx = r_i * cols + c_i;
                                    if idx >= row_count {
                                        break;
                                    }
                                    let entry = {
                                        let tab = self.pane(side).tab();
                                        tab.entries[tab.filtered_indices[idx]].clone()
                                    };
                                    let is_selected = self.pane(side).tab().selected.contains(&entry.path);
                                    let is_recent = !is_selected
                                        && is_modified_within_30_days(entry.modified.as_ref());
                                    let card_bg = if is_selected {
                                        p.bg_row_selected
                                    } else if is_recent {
                                        p.bg_mod30
                                    } else {
                                        p.bg_row_alt
                                    };
                                    let (crect, cresp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                                    ui.painter().rect_filled(crect, 3.0, card_bg);
                                    let stroke_col = if is_selected {
                                        p.border_active
                                    } else if cresp.hovered() {
                                        p.border_active
                                    } else {
                                        p.border_subtle
                                    };
                                    ui.painter().rect_stroke(
                                        crect,
                                        3.0,
                                        Stroke::new(if is_selected { 1.5_f32 } else { 1.0_f32 }, stroke_col),
                                        egui::StrokeKind::Inside,
                                    );

                                    // Thumbnail / Icon area
                                    let img_area = egui::Rect::from_min_size(
                                        egui::pos2(crect.left() + 6.0, crect.top() + 6.0),
                                        Vec2::new(card_w - 12.0, 76.0),
                                    );
                                    if !entry.is_dir && is_image_ext(&entry.ext) {
                                        if let Some(maybe_tex) = self.thumb_cache.get(&entry.path) {
                                            if let Some(tex) = maybe_tex {
                                                let tsz = tex.size_vec2();
                                                let scale = (img_area.width() / tsz.x.max(1.0))
                                                    .min(img_area.height() / tsz.y.max(1.0))
                                                    .min(1.0);
                                                let draw_sz = tsz * scale;
                                                let r_img = egui::Rect::from_center_size(img_area.center(), draw_sz);
                                                ui.painter().image(
                                                    tex.id(),
                                                    r_img,
                                                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                                    egui::Color32::WHITE,
                                                );
                                            }
                                        } else if !self.thumb_pending.contains(&entry.path) {
                                            self.thumb_pending.insert(entry.path.clone());
                                            let p_clone = entry.path.clone();
                                            let tx = self.bg_tx.clone();
                                            std::thread::spawn(move || {
                                                let rgba = decode_thumbnail_rgba(&p_clone, 112);
                                                let _ = tx.send(BgEvent::ThumbReady { path: p_clone, rgba });
                                            });
                                            ui.ctx().request_repaint();
                                        }
                                    } else if entry.is_dir {
                                        let mut iui = ui.new_child(
                                            egui::UiBuilder::new().max_rect(
                                                egui::Rect::from_center_size(img_area.center(), Vec2::new(28.0, 24.0)),
                                            ),
                                        );
                                        draw_folder_icon(&mut iui, egui::Color32::from_rgb(0xf6, 0xc9, 0x45));
                                    } else if let Some(tex) = self.shell_icons.get_icon(ui.ctx(), &entry.path, &entry.ext, false) {
                                        let r_img = egui::Rect::from_center_size(img_area.center(), Vec2::new(32.0, 32.0));
                                        ui.painter().image(
                                            tex.id(),
                                            r_img,
                                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                            egui::Color32::WHITE,
                                        );
                                    }

                                    // Truncated filename label at bottom of card
                                    let short_name: String = if entry.name.chars().count() > 14 {
                                        format!("{}…", entry.name.chars().take(13).collect::<String>())
                                    } else {
                                        entry.name.clone()
                                    };
                                    let galley = ui.painter().layout_no_wrap(
                                        short_name,
                                        egui::FontId::proportional(11.5),
                                        if is_selected { egui::Color32::WHITE } else { p.text_primary },
                                    );
                                    ui.painter().galley(
                                        egui::pos2(
                                            crect.center().x - galley.size().x * 0.5,
                                            crect.bottom() - 22.0,
                                        ),
                                        galley,
                                        if is_selected { egui::Color32::WHITE } else { p.text_primary },
                                    );

                                    if cresp.clicked() {
                                        set_active = true;
                                        let tab = self.pane_mut(side).tab_mut();
                                        if !ctrl_down {
                                            tab.selected.clear();
                                        }
                                        tab.selected.insert(entry.path.clone());
                                        tab.last_clicked_idx = Some(idx);
                                    }
                                    if cresp.double_clicked() {
                                        set_active = true;
                                        if entry.is_dir {
                                            nav_to = Some(entry.path.clone());
                                        } else if entry.ext.eq_ignore_ascii_case("zip") {
                                            self.enter_zip_archive(side, entry.path.clone());
                                        } else {
                                            open_file_path = Some(entry.path.clone());
                                        }
                                    }
                                }
                            });
                        }
                    });
            } else {
            let table_outer = ScrollArea::vertical()
                .id_salt(format!("table_scroll_{:?}", side))
                .max_height(avail_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let full_rect = ui.max_rect();
                    ui.set_clip_rect(full_rect);
                    // Draw continuous full-height vertical cyan column dividers (DOpus style)
                    let x1 = full_rect.left() + name_w;
                    let x2 = x1 + ext_w;
                    let x3 = x2 + size_w;
                    let x4 = x3 + date_w;
                    let grid_stroke = Stroke::new(1.0_f32, p.grid_line);
                    for x in [x1, x2, x3, x4] {
                        ui.painter().line_segment(
                            [egui::pos2(x, full_rect.top()), egui::pos2(x, full_rect.bottom())],
                            grid_stroke,
                        );
                    }

                    let bg_rect = ui.max_rect();
                    let bg_resp = ui.interact(
                        bg_rect,
                        ui.make_persistent_id(("pane_bg_click", side as u8)),
                        Sense::click(),
                    );
                    if bg_resp.clicked() || bg_resp.secondary_clicked() {
                        set_active = true;
                    }
                    bg_resp.context_menu(|ui| {
                        let cur_dir = self.pane(side).tab().path.clone();
                        if ui.button("新建文件夹 (F7)").clicked() {
                            self.active_pane = side;
                            self.trigger_new_folder();
                            ui.close_menu();
                        }
                        if ui.button("在此处打开终端 (Ctrl+E)").clicked() {
                            open_terminal_at(&cur_dir);
                            ui.close_menu();
                        }
                        if ui.button("在资源管理器中打开").clicked() {
                            reveal_in_explorer(&cur_dir);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("平铺视图 (Ctrl+B)").clicked() {
                            self.active_pane = side;
                            self.toggle_flat_view();
                            ui.close_menu();
                        }
                        if ui.button("同步对比 (Ctrl+S)").clicked() {
                            self.trigger_sync_compare();
                            ui.close_menu();
                        }
                        if ui.button("全选 (Ctrl+A)").clicked() {
                            let tab = self.pane_mut(side).tab_mut();
                            let all: HashSet<PathBuf> = tab
                                .filtered_indices
                                .iter()
                                .map(|&idx| tab.entries[idx].path.clone())
                                .collect();
                            tab.selected = all;
                            ui.close_menu();
                        }
                        if ui.button("刷新").clicked() {
                            self.refresh_pane(side);
                            ui.close_menu();
                        }
                    });

                    ui.spacing_mut().item_spacing.x = 0.0;
                    TableBuilder::new(ui)
                        .id_salt(format!("tbl_{:?}", side))
                        .striped(false)
                        .resizable(false)
                        .cell_layout(Layout::left_to_right(Align::Center))
                        .column(Column::exact(name_w))
                        .column(Column::exact(ext_w))
                        .column(Column::exact(size_w))
                        .column(Column::exact(date_w))
                        .column(Column::remainder().at_least(trailing_w))
                        .header(21.0, |mut header| {
                            let hdr_border = if self.config.dark_mode {
                                egui::Color32::from_rgb(0x50, 0xb4, 0xff)
                            } else {
                                egui::Color32::from_rgb(0x98, 0xb2, 0xcf)
                            };
                            let hdr_text_col = p.text_primary;
                            let hdr_btn = |ui: &mut Ui, label: String, centered: bool, draw_left_sep: bool, col_idx: u8, resize_delta: &mut Option<(u8, f32)>| -> egui::Response {
                                let r = ui.max_rect();
                                ui.painter().rect_filled(r, 0.0, p.bg_table_header);
                                let resp = if centered {
                                    ui.with_layout(Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                                        ui.add(
                                            egui::Button::new(
                                                RichText::new(label)
                                                    .size(12.0)
                                                    .color(hdr_text_col),
                                            )
                                            .fill(egui::Color32::TRANSPARENT)
                                            .stroke(Stroke::NONE),
                                        )
                                    })
                                    .inner
                                } else {
                                    ui.horizontal(|ui| {
                                        ui.add_space(4.0);
                                        ui.add(
                                            egui::Button::new(
                                                RichText::new(label)
                                                    .size(12.0)
                                                    .color(hdr_text_col),
                                            )
                                            .fill(egui::Color32::TRANSPARENT)
                                            .stroke(Stroke::NONE),
                                        )
                                    })
                                    .inner
                                };
                                // Draggable column divider handle on right edge of header cell
                                let grip = egui::Rect::from_min_max(
                                    egui::pos2(r.right() - 5.0, r.top()),
                                    egui::pos2(r.right() + 5.0, r.bottom()),
                                );
                                let g_resp = ui.interact(
                                    grip,
                                    ui.make_persistent_id(("col_resize", side as u8, col_idx)),
                                    Sense::drag(),
                                );
                                if g_resp.hovered() || g_resp.dragged() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                }
                                if g_resp.dragged() {
                                    *resize_delta = Some((col_idx, g_resp.drag_delta().x));
                                }
                                // Paint crisp 1px left separator AFTER fill so adjacent cells never overwrite it!
                                if draw_left_sep {
                                    ui.painter().line_segment(
                                        [egui::pos2(r.left() + 0.5, r.top()), egui::pos2(r.left() + 0.5, r.bottom())],
                                        Stroke::new(1.0_f32, hdr_border),
                                    );
                                }
                                if g_resp.hovered() || g_resp.dragged() {
                                    ui.painter().line_segment(
                                        [egui::pos2(r.right() - 0.5, r.top()), egui::pos2(r.right() - 0.5, r.bottom())],
                                        Stroke::new(2.0_f32, egui::Color32::WHITE),
                                    );
                                }
                                ui.painter().line_segment(
                                    [r.left_bottom(), r.right_bottom()],
                                    Stroke::new(1.0_f32, hdr_border),
                                );
                                resp
                            };
                            let mut resize_delta: Option<(u8, f32)> = None;
                            header.col(|ui| {
                                if hdr_btn(ui, format!("Name{}", arrow_for(SortColumn::Name)), false, false, 0, &mut resize_delta).clicked() {
                                    clicked_sort = Some(SortColumn::Name);
                                }
                            });
                            header.col(|ui| {
                                if hdr_btn(ui, format!("Ext{}", arrow_for(SortColumn::Ext)), true, true, 1, &mut resize_delta).clicked() {
                                    clicked_sort = Some(SortColumn::Ext);
                                }
                            });
                            header.col(|ui| {
                                if hdr_btn(ui, format!("Size{}", arrow_for(SortColumn::Size)), true, true, 2, &mut resize_delta).clicked() {
                                    clicked_sort = Some(SortColumn::Size);
                                }
                            });
                            header.col(|ui| {
                                if hdr_btn(ui, format!("Date{}", arrow_for(SortColumn::Modified)), true, true, 3, &mut resize_delta).clicked() {
                                    clicked_sort = Some(SortColumn::Modified);
                                }
                            });
                            header.col(|ui| {
                                // Seamless trailing blue header fill + left separator after Date
                                let r = ui.max_rect();
                                ui.painter().rect_filled(r, 0.0, p.bg_table_header);
                                ui.painter().line_segment(
                                    [egui::pos2(r.left() + 0.5, r.top()), egui::pos2(r.left() + 0.5, r.bottom())],
                                    Stroke::new(1.0_f32, hdr_border),
                                );
                                ui.painter().line_segment(
                                    [r.left_bottom(), r.right_bottom()],
                                    Stroke::new(1.0_f32, hdr_border),
                                );
                            });
                            if let Some((col_idx, dx)) = resize_delta {
                                match col_idx {
                                    0 => name_w = (name_w + dx).clamp(120.0, 700.0),
                                    1 => ext_w = (ext_w + dx).clamp(32.0, 140.0),
                                    2 => size_w = (size_w + dx).clamp(54.0, 180.0),
                                    3 => date_w = (date_w + dx).clamp(60.0, 180.0),
                                    _ => {}
                                }
                            }
                        })
                        .body(|body| {
                            body.rows(19.0, row_count, |mut row| {
                                let row_idx = row.index();
                                let entry = {
                                    let tab = self.pane(side).tab();
                                    let entry_idx = tab.filtered_indices[row_idx];
                                    tab.entries[entry_idx].clone()
                                };
                                let is_selected = self.pane(side).tab().selected.contains(&entry.path);
                                let is_recent = !is_selected
                                    && is_modified_within_30_days(entry.modified.as_ref());
                                row.set_selected(is_selected);

                                let name_color = if is_selected {
                                    egui::Color32::WHITE
                                } else {
                                    p.entry_color_with_dopus(
                                        &entry.path,
                                        &entry.name,
                                        entry.is_dir,
                                        &entry.ext,
                                        self.config.dark_mode,
                                        &self.dopus,
                                    )
                                };
                                let display_name = if show_rel {
                                    entry.rel_path.clone()
                                } else {
                                    entry.name.clone()
                                };

                                let mut row_clicked = false;
                                let mut row_double_clicked = false;
                                let mut row_right_clicked = false;

                                let pane_left = full_rect.left();
                                let pane_right = full_rect.right();
                                let paint_row_bg = |ui: &Ui| {
                                    let rect = ui.max_rect().expand2(egui::vec2(1.0, 0.0));
                                    // Strictly bound X to this pane's own rect so hover never bleeds into the opposite pane!
                                    let is_row_hovered = ui.input(|i| {
                                        i.pointer.hover_pos().is_some_and(|pos| {
                                            pos.y >= rect.top()
                                                && pos.y <= rect.bottom()
                                                && pos.x >= pane_left
                                                && pos.x <= pane_right
                                        })
                                    });
                                    if is_selected {
                                        ui.painter().rect_filled(rect, 0.0, p.bg_row_selected);
                                    } else if is_recent {
                                        ui.painter().rect_filled(rect, 0.0, p.bg_mod30);
                                    }
                                    if is_row_hovered && !is_selected {
                                        ui.painter().rect_filled(rect, 0.0, p.bg_row_hover);
                                    }
                                    ui.painter().line_segment(
                                        [rect.right_top(), rect.right_bottom()],
                                        Stroke::new(1.0_f32, p.grid_line),
                                    );
                                };

                                row.col(|ui| {
                                    let col_rect = ui.max_rect().expand2(egui::vec2(1.0, 0.0));
                                    paint_row_bg(ui);
                                    // Full-cell invisible click+drag layer so clicking/dragging ANYWHERE works!
                                    let cell_id = ui.make_persistent_id(("row_cell", side as u8, row_idx));
                                    let cell_resp = ui.interact(col_rect, cell_id, Sense::click_and_drag());
                                    if cell_resp.drag_started() {
                                        let mut drag_items: Vec<PathBuf> =
                                            self.pane(side).tab().selected.iter().cloned().collect();
                                        if !drag_items.contains(&entry.path) {
                                            drag_items = vec![entry.path.clone()];
                                        }
                                        self.dragging = Some((side, drag_items));
                                    }
                                    if cell_resp.clicked() {
                                        row_clicked = true;
                                    }
                                    if cell_resp.double_clicked() {
                                        row_double_clicked = true;
                                    }
                                    if cell_resp.secondary_clicked() {
                                        row_right_clicked = true;
                                    }
                                    let entry_menu_path = entry.path.clone();
                                    let entry_menu_name = entry.name.clone();
                                    let entry_menu_is_dir = entry.is_dir;
                                    let entry_menu_ext = entry.ext.clone();
                                    cell_resp.context_menu(|ui| {
                                        if ui.button("打开").clicked() {
                                            if entry_menu_is_dir {
                                                nav_to = Some(entry_menu_path.clone());
                                            } else {
                                                open_file_path = Some(entry_menu_path.clone());
                                            }
                                            ui.close_menu();
                                        }
                                        if ui.button("在资源管理器中显示").clicked() {
                                            reveal_in_explorer(&entry_menu_path);
                                            ui.close_menu();
                                        }
                                        if ui.button("在此处打开终端").clicked() {
                                            let dir = if entry_menu_is_dir {
                                                entry_menu_path.clone()
                                            } else {
                                                entry_menu_path
                                                    .parent()
                                                    .unwrap_or(&entry_menu_path)
                                                    .to_path_buf()
                                            };
                                            open_terminal_at(&dir);
                                            ui.close_menu();
                                        }
                                        if ui.button("复制完整路径").clicked() {
                                            ui.ctx().copy_text(
                                                entry_menu_path.to_string_lossy().to_string(),
                                            );
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button("复制到对侧面板 (F5)").clicked() {
                                            copy_to_other = true;
                                            ui.close_menu();
                                        }
                                        if ui.button("移动到对侧面板 (F6)").clicked() {
                                            move_to_other = true;
                                            ui.close_menu();
                                        }
                                        if ui.button("重命名 (F2)").clicked() {
                                            trigger_rename_target =
                                                Some((entry_menu_path.clone(), entry_menu_name.clone()));
                                            ui.close_menu();
                                        }
                                        if ui.button("删除 (F8)").clicked() {
                                            trigger_delete_single = Some(entry_menu_path.clone());
                                            ui.close_menu();
                                        }
                                        if entry_menu_ext.eq_ignore_ascii_case("zip")
                                            && ui.button("解压 ZIP 到对侧面板").clicked()
                                        {
                                            extract_zip_target = Some(entry_menu_path.clone());
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button("属性 (Alt+Enter)").clicked() {
                                            open_props = true;
                                            ui.close_menu();
                                        }
                                        if ui.button("加入文件集合 [Marked]").clicked() {
                                            add_to_col_flag = true;
                                            ui.close_menu();
                                        }
                                    });
                                    ui.add_space(4.0 + entry.depth as f32 * 14.0);
                                    if entry.is_dir {
                                        // Interactive DOpus 13 Expandable Folder chevron (> / v)
                                        let is_exp = self.pane(side).tab().expanded_inline.contains(&entry.path);
                                        let (cr, cresp) = ui.allocate_exact_size(Vec2::new(11.0, 14.0), Sense::click());
                                        let cc = cr.center();
                                        let cyan = egui::Color32::from_rgb(0x22, 0xa9, 0xff);
                                        if is_exp {
                                            ui.painter().line_segment([egui::pos2(cc.x - 3.0, cc.y - 1.5), egui::pos2(cc.x, cc.y + 1.5)], Stroke::new(1.3_f32, cyan));
                                            ui.painter().line_segment([egui::pos2(cc.x, cc.y + 1.5), egui::pos2(cc.x + 3.0, cc.y - 1.5)], Stroke::new(1.3_f32, cyan));
                                        } else {
                                            ui.painter().line_segment([egui::pos2(cc.x - 1.5, cc.y - 3.0), egui::pos2(cc.x + 1.5, cc.y)], Stroke::new(1.3_f32, cyan));
                                            ui.painter().line_segment([egui::pos2(cc.x + 1.5, cc.y), egui::pos2(cc.x - 1.5, cc.y + 3.0)], Stroke::new(1.3_f32, cyan));
                                        }
                                        if cresp.on_hover_text("展开/折叠子目录").clicked() {
                                            toggle_inline_dir = Some(entry.path.clone());
                                            set_active = true;
                                        }
                                        draw_folder_icon(ui, egui::Color32::from_rgb(0xf6, 0xc9, 0x45));
                                    } else {
                                        ui.add_space(11.0);
                                        if let Some(tex) = self.shell_icons.get_icon(ui.ctx(), &entry.path, &entry.ext, false) {
                                            ui.image((tex.id(), Vec2::new(14.0, 14.0)));
                                        } else if entry.ext.eq_ignore_ascii_case("zip") {
                                            draw_zip_icon(ui);
                                        } else {
                                            draw_file_icon(ui, name_color);
                                        }
                                    }
                                    ui.add_space(4.0);
                                    let resp = ui.add(
                                        egui::Label::new(
                                            RichText::new(display_name).color(name_color),
                                        )
                                        .truncate()
                                        .sense(Sense::click()),
                                    );
                                    if resp.clicked() {
                                        row_clicked = true;
                                    }
                                    if resp.double_clicked() {
                                        row_double_clicked = true;
                                    }
                                    if resp.secondary_clicked() {
                                        row_right_clicked = true;
                                    }
                                    resp.context_menu(|ui| {
                                        if ui.button("打开").clicked() {
                                            if entry.is_dir {
                                                nav_to = Some(entry.path.clone());
                                            } else {
                                                open_file_path = Some(entry.path.clone());
                                            }
                                            ui.close_menu();
                                        }
                                        if ui.button("在资源管理器中显示").clicked() {
                                            reveal_in_explorer(&entry.path);
                                            ui.close_menu();
                                        }
                                        if ui.button("在此处打开终端").clicked() {
                                            let dir = if entry.is_dir {
                                                entry.path.clone()
                                            } else {
                                                entry
                                                    .path
                                                    .parent()
                                                    .unwrap_or(&entry.path)
                                                    .to_path_buf()
                                            };
                                            open_terminal_at(&dir);
                                            ui.close_menu();
                                        }
                                        if ui.button("复制完整路径").clicked() {
                                            ui.ctx().copy_text(
                                                entry.path.to_string_lossy().to_string(),
                                            );
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button("复制到对侧面板 (F5)").clicked() {
                                            copy_to_other = true;
                                            ui.close_menu();
                                        }
                                        if ui.button("移动到对侧面板 (F6)").clicked() {
                                            move_to_other = true;
                                            ui.close_menu();
                                        }
                                        if ui.button("重命名 (F2)").clicked() {
                                            trigger_rename_target =
                                                Some((entry.path.clone(), entry.name.clone()));
                                            ui.close_menu();
                                        }
                                        if ui.button("删除 (F8)").clicked() {
                                            trigger_delete_single = Some(entry.path.clone());
                                            ui.close_menu();
                                        }
                                        if entry.ext.eq_ignore_ascii_case("zip")
                                            && ui.button("解压 ZIP 到对侧面板").clicked()
                                        {
                                            extract_zip_target = Some(entry.path.clone());
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button("属性 (Alt+Enter)").clicked() {
                                            open_props = true;
                                            ui.close_menu();
                                        }
                                        if ui.button("加入文件集合 [Marked]").clicked() {
                                            add_to_col_flag = true;
                                            ui.close_menu();
                                        }
                                    });
                                });

                                row.col(|ui| {
                                    paint_row_bg(ui);
                                    ui.add_space(5.0);
                                    let txt = if entry.is_dir {
                                        "".to_string()
                                    } else {
                                        entry.ext.to_uppercase()
                                    };
                                    let resp = ui.add(
                                        egui::Label::new(
                                            RichText::new(txt).small().color(if is_selected {
                                                egui::Color32::WHITE
                                            } else {
                                                p.text_secondary
                                            }),
                                        )
                                        .sense(Sense::click()),
                                    );
                                    if resp.clicked() {
                                        row_clicked = true;
                                    }
                                    if resp.double_clicked() {
                                        row_double_clicked = true;
                                    }
                                });

                                row.col(|ui| {
                                    paint_row_bg(ui);
                                    let size_txt = if entry.is_dir && !entry.folder_size_computed {
                                        "".to_string()
                                    } else {
                                        crate::fs_ops::format_size(entry.size)
                                    };
                                    let resp = ui
                                        .with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.add_space(6.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(size_txt).small().color(if is_selected {
                                                        egui::Color32::WHITE
                                                    } else if is_recent {
                                                        p.text_status
                                                    } else {
                                                        p.text_primary
                                                    }),
                                                )
                                                .sense(Sense::click()),
                                            )
                                        })
                                        .inner;
                                    if resp.clicked() {
                                        row_clicked = true;
                                    }
                                    if resp.double_clicked() {
                                        row_double_clicked = true;
                                    }
                                });

                                row.col(|ui| {
                                    paint_row_bg(ui);
                                    let mod_txt = entry
                                        .modified
                                        .as_ref()
                                        .map(format_relative_date)
                                        .unwrap_or_else(|| "-".into());
                                    let resp = ui
                                        .with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.add_space(6.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(mod_txt).small().color(if is_selected {
                                                        egui::Color32::WHITE
                                                    } else if is_recent {
                                                        p.text_primary
                                                    } else {
                                                        p.text_secondary
                                                    }),
                                                )
                                                .sense(Sense::click()),
                                            )
                                        })
                                        .inner;
                                    if resp.clicked() {
                                        row_clicked = true;
                                    }
                                    if resp.double_clicked() {
                                        row_double_clicked = true;
                                    }
                                });

                                // 5th trailing column (leaves right space dark like real DOpus, still clickable for the row!)
                                row.col(|ui| {
                                    let rect = ui.max_rect().expand2(egui::vec2(1.0, 0.0));
                                    let is_row_hovered = ui.input(|i| {
                                        i.pointer.hover_pos().is_some_and(|pos| {
                                            pos.y >= rect.top()
                                                && pos.y <= rect.bottom()
                                                && pos.x >= pane_left
                                                && pos.x <= pane_right
                                        })
                                    });
                                    if is_selected {
                                        ui.painter().rect_filled(rect, 0.0, p.bg_row_selected);
                                    } else if is_row_hovered {
                                        ui.painter().rect_filled(rect, 0.0, p.bg_row_hover);
                                    }
                                    let t_resp = ui.interact(
                                        rect,
                                        ui.make_persistent_id(("row_trail", side as u8, row_idx)),
                                        Sense::click(),
                                    );
                                    if t_resp.clicked() {
                                        row_clicked = true;
                                    }
                                    if t_resp.double_clicked() {
                                        row_double_clicked = true;
                                    }
                                });

                                if row_clicked || row_right_clicked {
                                    set_active = true;
                                    let tab = self.pane_mut(side).tab_mut();
                                    if row_right_clicked && !tab.selected.contains(&entry.path) {
                                        tab.selected.clear();
                                        tab.selected.insert(entry.path.clone());
                                        tab.last_clicked_idx = Some(row_idx);
                                    } else if row_clicked {
                                        if shift_down {
                                            if let Some(last) = tab.last_clicked_idx {
                                                let (start, end) = if last < row_idx {
                                                    (last, row_idx)
                                                } else {
                                                    (row_idx, last)
                                                };
                                                if !ctrl_down {
                                                    tab.selected.clear();
                                                }
                                                for idx in start..=end {
                                                    let ei = tab.filtered_indices[idx];
                                                    tab.selected.insert(tab.entries[ei].path.clone());
                                                }
                                            } else {
                                                tab.selected.insert(entry.path.clone());
                                            }
                                        } else if ctrl_down {
                                            if !tab.selected.remove(&entry.path) {
                                                tab.selected.insert(entry.path.clone());
                                            }
                                            tab.last_clicked_idx = Some(row_idx);
                                        } else {
                                            tab.selected.clear();
                                            tab.selected.insert(entry.path.clone());
                                            tab.last_clicked_idx = Some(row_idx);
                                        }
                                    }
                                }

                                if row_double_clicked {
                                    set_active = true;
                                    if self.pane(side).tab().zip_archive.is_some() {
                                        // Inside virtual ZIP browsing: stay read-only
                                    } else if entry.is_dir {
                                        nav_to = Some(entry.path.clone());
                                    } else if entry.ext.eq_ignore_ascii_case("zip") {
                                        self.enter_zip_archive(side, entry.path.clone());
                                    } else {
                                        open_file_path = Some(entry.path.clone());
                                    }
                                }
                            });
                        });
                });
            let _ = table_outer;
            }
            {
                let (old_n, old_e, old_s, old_d) = {
                    let ps = self.pane(side);
                    (ps.col_name_w, ps.col_ext_w, ps.col_size_w, ps.col_date_w)
                };
                if (old_n - name_w).abs() > 0.1
                    || (old_e - ext_w).abs() > 0.1
                    || (old_s - size_w).abs() > 0.1
                    || (old_d - date_w).abs() > 0.1
                {
                    let ps = self.pane_mut(side);
                    ps.col_name_w = name_w;
                    ps.col_ext_w = ext_w;
                    ps.col_size_w = size_w;
                    ps.col_date_w = date_w;
                    self.config.col_name_w = name_w;
                    self.config.col_ext_w = ext_w;
                    self.config.col_size_w = size_w;
                    self.config.col_date_w = date_w;
                    save_config(&self.config);
                }
            }

            // Highlight drop target & handle drag-and-drop release onto this pane
            if let Some((drag_src, ref drag_items)) = self.dragging.clone() {
                if drag_src != side {
                    let drop_rect = ui.min_rect();
                    if ui.rect_contains_pointer(drop_rect) {
                        ui.painter().rect_stroke(
                            drop_rect,
                            2.0,
                            Stroke::new(2.5_f32, p.border_active),
                            egui::StrokeKind::Inside,
                        );
                        if ui.input(|i| i.pointer.any_released()) {
                            let is_move = ui.input(|i| i.modifiers.shift);
                            let dest_dir = self.pane(side).tab().path.clone();
                            self.op_ctrl = OpControl::new();
                            spawn_copy_or_move(drag_items.clone(), dest_dir, is_move, self.op_tx.clone(), self.op_ctrl.clone());
                            self.dragging = None;
                        }
                    }
                }
            }

            if let Some(col) = clicked_sort {
                let tab = self.pane_mut(side).tab_mut();
                if tab.sort_col == col {
                    tab.sort_order = tab.sort_order.toggle();
                } else {
                    tab.sort_col = col;
                    tab.sort_order = SortOrder::Asc;
                }
                should_sort_filter = true;
            }

            // Bottom Folder Tabs Bar (Directory Opus style)
            egui::Frame::new()
                .fill(p.bg_base)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .inner_margin(egui::Margin::symmetric(4, 2))
                .show(ui, |ui| {
                    ScrollArea::horizontal()
                        .id_salt(format!("tabs_{:?}", side))
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                        )
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                let active_idx = self.pane(side).active_tab;
                                let tabs_meta: Vec<(usize, String, bool)> = self
                                    .pane(side)
                                    .tabs
                                    .iter()
                                    .enumerate()
                                    .map(|(i, t)| (i, t.title(), t.locked))
                                    .collect();
                                let tab_count = tabs_meta.len();
                                for (i, title, is_locked) in tabs_meta {
                                    let selected = i == active_idx;
                                    let display_title = if is_locked {
                                        format!("[锁] {}", title)
                                    } else {
                                        title
                                    };
                                    let btn_fill = if selected {
                                        p.bg_tab_active
                                    } else {
                                        p.bg_tab_inactive
                                    };
                                    let txt_color = if selected {
                                        p.text_primary
                                    } else {
                                        p.text_secondary
                                    };
                                    let tab_stroke = if selected {
                                        Stroke::new(1.0_f32, p.border_active)
                                    } else {
                                        Stroke::new(1.0_f32, p.border_subtle)
                                    };
                                    let tab_clicked = ui
                                        .horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 3.0;
                                            let frame_resp = egui::Frame::new()
                                                .fill(btn_fill)
                                                .stroke(tab_stroke)
                                                .inner_margin(egui::Margin::symmetric(5, 2))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 4.0;
                                                        draw_folder_icon(
                                                            ui,
                                                            egui::Color32::from_rgb(0xf6, 0xc9, 0x45),
                                                        );
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(display_title)
                                                                    .small()
                                                                    .color(txt_color),
                                                            )
                                                            .sense(Sense::click()),
                                                        )
                                                    })
                                                    .inner
                                                });
                                            frame_resp.inner
                                        })
                                        .inner;
                                    if tab_clicked.clicked() {
                                        switch_tab = Some(i);
                                        set_active = true;
                                    }
                                    if tab_clicked.middle_clicked() && tab_count > 1 && !is_locked {
                                        tab_to_close = Some(i);
                                    }
                                    tab_clicked.context_menu(|ui| {
                                        if ui.button(if is_locked { "解锁此标签" } else { "锁定此标签" }).clicked() {
                                            toggle_lock_tab = Some(i);
                                            ui.close_menu();
                                        }
                                        if tab_count > 1 && !is_locked && ui.button("关闭标签").clicked() {
                                            tab_to_close = Some(i);
                                            ui.close_menu();
                                        }
                                    });
                                    if tab_count > 1 && !is_locked && ui.small_button("×").clicked() {
                                        tab_to_close = Some(i);
                                    }
                                }
                                if ui
                                    .small_button("+")
                                    .on_hover_text("新建标签页 (Ctrl+T)")
                                    .clicked()
                                {
                                    tab_to_add = true;
                                    set_active = true;
                                }
                            });
                        });
                });

            // Per-pane Status Bar (exact DOpus layout: dirs / files / size + disk free bar)
            let cur_pane_path = self.pane(side).tab().path.clone();
            let disk_info = self.cached_disk_space(&cur_pane_path);
            egui::Frame::new()
                .fill(p.bg_statusbar)
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let tab = self.pane(side).tab();
                        let (mut td, mut sd, mut tf, mut sf) = (0usize, 0usize, 0usize, 0usize);
                        let mut total_bytes = 0u64;
                        let mut sel_bytes = 0u64;
                        for &ei in &tab.filtered_indices {
                            let e = &tab.entries[ei];
                            let is_sel = tab.selected.contains(&e.path);
                            if e.is_dir {
                                td += 1;
                                if is_sel {
                                    sd += 1;
                                }
                            } else {
                                tf += 1;
                                total_bytes += e.size;
                                if is_sel {
                                    sf += 1;
                                    sel_bytes += e.size;
                                }
                            }
                        }
                        ui.spacing_mut().item_spacing.x = 4.0;
                        draw_folder_icon(ui, egui::Color32::from_rgb(0xf6, 0xc9, 0x45));
                        ui.label(RichText::new(format!("{} / {}", sd, td)).small().color(p.text_status));
                        ui.add_space(6.0);
                        draw_file_icon(ui, p.text_secondary);
                        ui.label(RichText::new(format!("{} / {}", sf, tf)).small().color(p.text_status));
                        ui.add_space(6.0);
                        let size_resp = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "{} / {}",
                                        crate::fs_ops::format_size(sel_bytes),
                                        crate::fs_ops::format_size(total_bytes),
                                    ))
                                    .small()
                                    .color(p.text_status),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_text("点击查看当前目录文件类型占比饼图");
                        if size_resp.clicked() {
                            open_pie_chart = true;
                        }

                        if let Some((free_b, total_b)) = disk_info {
                            let used_frac = (1.0 - (free_b as f32 / total_b.max(1) as f32)).clamp(0.0, 1.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(56.0, 10.0), Sense::hover());
                                ui.painter().rect_filled(bar_rect, 1.0, egui::Color32::from_rgb(0x28, 0x3c, 0x28));
                                let used_w = bar_rect.width() * used_frac;
                                let used_rect = egui::Rect::from_min_size(bar_rect.min, Vec2::new(used_w, bar_rect.height()));
                                let bar_col = if used_frac > 0.85 {
                                    egui::Color32::from_rgb(0xf0, 0x68, 0x40)
                                } else {
                                    egui::Color32::from_rgb(0x68, 0xf0, 0x40)
                                };
                                ui.painter().rect_filled(used_rect, 1.0, bar_col);
                                ui.painter().rect_stroke(bar_rect, 1.0, Stroke::new(1.0_f32, p.border_subtle), egui::StrokeKind::Inside);

                                ui.label(
                                    RichText::new(crate::fs_ops::format_size(free_b))
                                        .small()
                                        .color(p.text_primary),
                                );
                            });
                        }
                    });
                });
        });

        if set_active {
            self.active_pane = side;
        }
        if should_sort_filter {
            let show_hidden = self.config.show_hidden;
            self.pane_mut(side)
                .tab_mut()
                .apply_sort_and_filter(show_hidden);
        }
        if let Some(idx) = switch_tab {
            self.pane_mut(side).active_tab = idx;
        }
        if let Some(idx) = tab_to_close {
            self.close_tab(side, idx);
        }
        if tab_to_add {
            let p = self.pane(side).tab().path.clone();
            self.open_new_tab(side, p);
        }
        if go_back {
            let prev = self.pane_mut(side).tab_mut().history_back.pop();
            if let Some(prev_path) = prev {
                let cur = self.pane(side).tab().path.clone();
                self.pane_mut(side).tab_mut().history_forward.push(cur);
                self.navigate_pane(side, prev_path, false);
            }
        }
        if go_forward {
            let next = self.pane_mut(side).tab_mut().history_forward.pop();
            if let Some(next_path) = next {
                let cur = self.pane(side).tab().path.clone();
                self.pane_mut(side).tab_mut().history_back.push(cur);
                self.navigate_pane(side, next_path, false);
            }
        }
        if sync_from_other {
            let other_path = self.pane(Self::opposite(side)).tab().path.clone();
            self.navigate_pane(side, other_path, true);
        }
        if let Some(target) = nav_to {
            self.navigate_pane(side, target, true);
        }
        if let Some(file) = open_file_path {
            if let Err(e) = open::that(&file) {
                self.set_status(format!("打开失败: {}", e), true);
            }
        }
        if copy_to_other {
            self.active_pane = side;
            self.trigger_copy_or_move(false);
        }
        if move_to_other {
            self.active_pane = side;
            self.trigger_copy_or_move(true);
        }
        if let Some((target, new_name)) = trigger_rename_target {
            self.modal = ModalState::Rename {
                pane: side,
                target,
                new_name,
            };
        }
        if let Some(path) = trigger_delete_single {
            self.modal = ModalState::DeleteConfirm {
                items: vec![path],
                use_recycle_bin: true,
            };
        }
        if let Some(zip_path) = extract_zip_target {
            let dest_dir = self.pane(Self::opposite(side)).tab().path.clone();
            let tx = self.op_tx.clone();
            spawn_extract_zip(zip_path, dest_dir, tx);
        }
        if open_props {
            self.active_pane = side;
            self.trigger_properties();
        }
        if add_to_col_flag {
            self.active_pane = side;
            self.add_selected_to_collection(side, "Marked");
        }
        if let Some(dir_path) = toggle_inline_dir {
            let tab = self.pane_mut(side).tab_mut();
            if !tab.expanded_inline.remove(&dir_path) {
                tab.expanded_inline.insert(dir_path);
            }
            self.spawn_load_pane_tab(side);
        }
        if let Some(idx) = toggle_lock_tab {
            if let Some(t) = self.pane_mut(side).tabs.get_mut(idx) {
                t.locked = !t.locked;
            }
        }
        if open_pie_chart {
            let tab = self.pane(side).tab();
            let breakdown = compute_ext_breakdown(&tab.entries);
            self.modal = ModalState::PieChart {
                title: tab.title(),
                breakdown,
            };
        }
    }

    fn render_preview_pane(&self, ui: &mut Ui, p: &ThemePalette) {
        ui.label(RichText::new("预览窗格").strong().color(p.text_secondary));
        ui.separator();

        let Some(data) = &self.preview_data else {
            ui.label(RichText::new("选择单个文件或文件夹以预览").color(p.text_secondary));
            return;
        };

        let name = data
            .path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| data.path.to_string_lossy().to_string());

        ui.label(RichText::new(name).strong().color(p.text_primary));
        ui.label(
            RichText::new(format!(
                "大小: {} · 修改: {}",
                if data.is_dir {
                    "文件夹".into()
                } else {
                    crate::fs_ops::format_size(data.size)
                },
                data.modified
            ))
            .small()
            .color(p.text_secondary),
        );
        ui.separator();

        ScrollArea::vertical().id_salt("preview_scroll").show(ui, |ui| match &data.kind {
            PreviewKind::Text {
                content,
                total_lines,
                truncated,
            } => {
                ui.label(
                    RichText::new(format!(
                        "文本 · {} 行{}",
                        total_lines,
                        if *truncated { " (已截断前 64KB)" } else { "" }
                    ))
                    .small()
                    .color(p.text_secondary),
                );
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(content)
                            .monospace()
                            .size(12.0)
                            .color(p.text_primary),
                    )
                    .wrap(),
                );
            }
            PreviewKind::Image { width, height } => {
                ui.label(
                    RichText::new(format!("图片 · {} × {} px", width, height))
                        .small()
                        .color(p.text_secondary),
                );
                ui.add_space(6.0);
                if let Some((tex_path, handle)) = &self.preview_texture {
                    if tex_path == &data.path {
                        let max_w = ui.available_width().max(120.0);
                        let aspect = *height as f32 / (*width).max(1) as f32;
                        let draw_w = max_w.min(360.0);
                        let draw_h = (draw_w * aspect).min(420.0);
                        ui.image((handle.id(), Vec2::new(draw_w, draw_h)));
                    }
                }
            }
            PreviewKind::Directory { files, dirs } => {
                ui.label(format!("包含 {} 个子文件夹、{} 个文件", dirs, files));
            }
            PreviewKind::Binary { hex_snippet } => {
                ui.label(RichText::new("二进制文件 (Hex 前256字节)").small().color(p.text_secondary));
                ui.add_space(4.0);
                ui.label(RichText::new(hex_snippet).monospace().size(11.0));
            }
            PreviewKind::Empty => {
                ui.label("空文件");
            }
            PreviewKind::Error(e) => {
                ui.colored_label(p.danger, format!("无法预览: {}", e));
            }
        });
    }

    fn render_modals(&mut self, ctx: &Context, p: &ThemePalette) {
        let modal = self.modal.clone();
        match modal {
            ModalState::None => {}
            ModalState::NewFolder { pane, mut name } => {
                let mut close = false;
                let mut confirm = false;
                egui::Window::new("新建文件夹")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("文件夹名称:");
                    });
                    let resp = ui.text_edit_singleline(&mut name);
                    if self.modal_needs_focus {
                        resp.request_focus();
                        self.modal_needs_focus = false;
                    }
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            confirm = true;
                        }
                        ui.horizontal(|ui| {
                            if ui.button("创建").clicked() {
                                confirm = true;
                            }
                            if ui.button("取消").clicked() {
                                close = true;
                            }
                        });
                    });
                if confirm && !name.trim().is_empty() {
                    let target = self.pane(pane).tab().path.join(name.trim());
                    match fs::create_dir_all(&target) {
                        Ok(_) => {
                            self.refresh_pane(pane);
                            self.set_status(format!("已创建文件夹: {}", name.trim()), false);
                        }
                        Err(e) => self.set_status(format!("创建失败: {}", e), true),
                    }
                    self.modal = ModalState::None;
                } else if close {
                    self.modal = ModalState::None;
                } else {
                    self.modal = ModalState::NewFolder { pane, name };
                }
            }
            ModalState::Rename {
                pane,
                target,
                mut new_name,
            } => {
                let mut close = false;
                let mut confirm = false;
                egui::Window::new("重命名")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                    ui.label("新名称:");
                    let resp = ui.text_edit_singleline(&mut new_name);
                    if self.modal_needs_focus {
                        resp.request_focus();
                        self.modal_needs_focus = false;
                    }
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            confirm = true;
                        }
                        ui.horizontal(|ui| {
                            if ui.button("确定").clicked() {
                                confirm = true;
                            }
                            if ui.button("取消").clicked() {
                                close = true;
                            }
                        });
                    });
                if confirm && !new_name.trim().is_empty() {
                    if let Some(parent) = target.parent() {
                        let dst = parent.join(new_name.trim());
                        match fs::rename(&target, &dst) {
                            Ok(_) => {
                                self.refresh_pane(pane);
                                self.set_status(format!("已重命名为: {}", new_name.trim()), false);
                            }
                            Err(e) => self.set_status(format!("重命名失败: {}", e), true),
                        }
                    }
                    self.modal = ModalState::None;
                } else if close {
                    self.modal = ModalState::None;
                } else {
                    self.modal = ModalState::Rename {
                        pane,
                        target,
                        new_name,
                    };
                }
            }
            ModalState::DeleteConfirm {
                items,
                mut use_recycle_bin,
            } => {
                let mut close = false;
                let mut confirm = false;
                egui::Window::new("确认删除")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.label(format!("确定要删除以下 {} 个项目吗？", items.len()));
                        ui.checkbox(&mut use_recycle_bin, "移至系统回收站（推荐）");
                        ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                            for it in items.iter().take(20) {
                                ui.label(RichText::new(it.to_string_lossy()).small());
                            }
                            if items.len() > 20 {
                                ui.label(format!("... 还有 {} 项", items.len() - 20));
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui
                                .button(RichText::new("确认删除").color(p.danger))
                                .clicked()
                            {
                                confirm = true;
                            }
                            if ui.button("取消").clicked() {
                                close = true;
                            }
                        });
                    });
                if confirm {
                    let tx = self.op_tx.clone();
                    self.op_ctrl = OpControl::new();
                    spawn_delete(items, use_recycle_bin, tx, self.op_ctrl.clone());
                    self.modal = ModalState::None;
                } else if close {
                    self.modal = ModalState::None;
                } else {
                    self.modal = ModalState::DeleteConfirm {
                        items,
                        use_recycle_bin,
                    };
                }
            }
            ModalState::BatchRename {
                pane,
                entries,
                mut rule,
            } => {
                let mut close = false;
                let mut apply = false;
                egui::Window::new("批量重命名 (Batch Rename)")
                    .default_width(680.0)
                    .collapsible(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        egui::Grid::new("batch_grid").num_columns(4).spacing([8.0, 6.0]).show(ui, |ui| {
                            ui.label("查找:");
                            ui.text_edit_singleline(&mut rule.find);
                            ui.label("替换为:");
                            ui.text_edit_singleline(&mut rule.replace);
                            ui.end_row();

                            ui.label("前缀:");
                            ui.text_edit_singleline(&mut rule.prefix);
                            ui.label("后缀:");
                            ui.text_edit_singleline(&mut rule.suffix);
                            ui.end_row();

                            ui.label("大小写:");
                            egui::ComboBox::from_id_salt("case_mode")
                                .selected_text(match rule.case_mode {
                                    BatchCaseMode::Keep => "保持不变",
                                    BatchCaseMode::Lower => "全部小写",
                                    BatchCaseMode::Upper => "全部大写",
                                    BatchCaseMode::Title => "首字母大写",
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut rule.case_mode, BatchCaseMode::Keep, "保持不变");
                                    ui.selectable_value(&mut rule.case_mode, BatchCaseMode::Lower, "全部小写");
                                    ui.selectable_value(&mut rule.case_mode, BatchCaseMode::Upper, "全部大写");
                                    ui.selectable_value(&mut rule.case_mode, BatchCaseMode::Title, "首字母大写");
                                });
                            ui.checkbox(&mut rule.apply_to_ext, "同时作用于扩展名");
                            ui.end_row();
                        });

                        ui.horizontal(|ui| {
                            ui.checkbox(&mut rule.use_regex, "正则模式 (支持 ^ $ . * + ? \\d \\w \\s [...] (...) $1)");
                            if rule.use_regex {
                                ui.checkbox(&mut rule.case_insensitive, "忽略大小写");
                            }
                        });

                        ui.horizontal(|ui| {
                            ui.checkbox(&mut rule.use_numbering, "追加序号");
                            ui.label("起始:");
                            ui.add(egui::DragValue::new(&mut rule.num_start).range(0..=9999));
                            ui.label("位数:");
                            ui.add(egui::DragValue::new(&mut rule.num_padding).range(1..=8));
                        });

                        ui.separator();
                        // Conflict pre-check: detect duplicate new names or collisions with existing files
                        let proposed: Vec<String> = entries
                            .iter()
                            .enumerate()
                            .map(|(idx, e)| compute_batch_new_name(e, idx, &rule))
                            .collect();
                        let mut name_counts: HashMap<String, usize> = HashMap::new();
                        for n in &proposed {
                            *name_counts.entry(n.to_lowercase()).or_insert(0) += 1;
                        }
                        let src_set: HashSet<String> = entries.iter().map(|e| e.name.to_lowercase()).collect();
                        let mut conflict_count = 0usize;
                        let conflicts: Vec<Option<&'static str>> = entries
                            .iter()
                            .enumerate()
                            .map(|(idx, e)| {
                                let new_name = &proposed[idx];
                                if new_name.trim().is_empty() {
                                    conflict_count += 1;
                                    return Some("空名称");
                                }
                                if name_counts.get(&new_name.to_lowercase()).copied().unwrap_or(0) > 1 {
                                    conflict_count += 1;
                                    return Some("组内重名冲突");
                                }
                                if new_name != &e.name && !src_set.contains(&new_name.to_lowercase()) {
                                    if let Some(parent) = e.path.parent() {
                                        if parent.join(new_name).exists() {
                                            conflict_count += 1;
                                            return Some("目标已存在");
                                        }
                                    }
                                }
                                None
                            })
                            .collect();

                        ui.horizontal(|ui| {
                            ui.label(RichText::new("实时预览:").strong());
                            if conflict_count > 0 {
                                ui.colored_label(
                                    p.danger,
                                    format!("⚠ 检测到 {} 处命名冲突，请调整规则后再执行", conflict_count),
                                );
                            }
                        });

                        ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            TableBuilder::new(ui)
                                .striped(true)
                                .column(Column::remainder().at_least(220.0))
                                .column(Column::remainder().at_least(220.0))
                                .header(20.0, |mut h| {
                                    h.col(|ui| {
                                        ui.strong("原名称");
                                    });
                                    h.col(|ui| {
                                        ui.strong("新名称");
                                    });
                                })
                                .body(|body| {
                                    body.rows(20.0, entries.len(), |mut row| {
                                        let idx = row.index();
                                        let entry = &entries[idx];
                                        let new_name = &proposed[idx];
                                        let changed = new_name != &entry.name;
                                        let conflict = conflicts[idx];
                                        row.col(|ui| {
                                            ui.label(&entry.name);
                                        });
                                        row.col(|ui| {
                                            if let Some(reason) = conflict {
                                                ui.colored_label(p.danger, format!("{} [{}]", new_name, reason));
                                            } else {
                                                ui.colored_label(
                                                    if changed { p.success } else { p.text_secondary },
                                                    new_name,
                                                );
                                            }
                                        });
                                    });
                                });
                        });

                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(conflict_count == 0, egui::Button::new("执行重命名"))
                                .clicked()
                            {
                                apply = true;
                            }
                            if ui.button("取消").clicked() {
                                close = true;
                            }
                        });
                    });

                if apply {
                    let mut ok = 0usize;
                    let mut fail = 0usize;
                    for (idx, entry) in entries.iter().enumerate() {
                        let new_name = compute_batch_new_name(entry, idx, &rule);
                        if new_name == entry.name {
                            continue;
                        }
                        if let Some(parent) = entry.path.parent() {
                            let dst = parent.join(&new_name);
                            match fs::rename(&entry.path, &dst) {
                                Ok(_) => ok += 1,
                                Err(_) => fail += 1,
                            }
                        }
                    }
                    self.refresh_pane(pane);
                    self.set_status(
                        format!("批量重命名完成: 成功 {} 项, 失败 {} 项", ok, fail),
                        fail > 0,
                    );
                    self.modal = ModalState::None;
                } else if close {
                    self.modal = ModalState::None;
                } else {
                    self.modal = ModalState::BatchRename {
                        pane,
                        entries,
                        rule,
                    };
                }
            }
            ModalState::Properties {
                entry,
                folder_stats,
            } => {
                let mut close = false;
                egui::Window::new("属性 (Properties)")
                    .collapsible(false)
                    .resizable(false)
                    .default_width(460.0)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        egui::Grid::new("props_grid")
                            .num_columns(2)
                            .spacing([14.0, 6.0])
                            .show(ui, |ui| {
                                ui.strong("名称:");
                                ui.label(&entry.name);
                                ui.end_row();

                                ui.strong("类型:");
                                ui.label(if entry.is_dir {
                                    "文件夹".to_string()
                                } else if entry.ext.is_empty() {
                                    "文件".to_string()
                                } else {
                                    format!("{} 文件", entry.ext.to_uppercase())
                                });
                                ui.end_row();

                                ui.strong("路径:");
                                ui.label(RichText::new(entry.path.to_string_lossy()).small());
                                ui.end_row();

                                if let Some((dirs, files, total_b)) = folder_stats {
                                    ui.strong("包含:");
                                    ui.label(format!("{} 个子文件夹、{} 个文件", dirs, files));
                                    ui.end_row();
                                    ui.strong("总大小:");
                                    ui.label(format!(
                                        "{} ({} bytes)",
                                        crate::fs_ops::format_size(total_b),
                                        total_b
                                    ));
                                    ui.end_row();
                                } else if entry.is_dir {
                                    ui.strong("统计:");
                                    ui.label("正在后台统计目录大小...");
                                    ui.end_row();
                                    ctx.request_repaint();
                                } else {
                                    ui.strong("大小:");
                                    ui.label(format!(
                                        "{} ({} bytes)",
                                        crate::fs_ops::format_size(entry.size),
                                        entry.size
                                    ));
                                    ui.end_row();
                                }

                                ui.strong("修改时间:");
                                ui.label(
                                    entry
                                        .modified
                                        .map(|m| m.format("%Y/%m/%d %H:%M:%S").to_string())
                                        .unwrap_or_else(|| "-".into()),
                                );
                                ui.end_row();

                                ui.strong("创建时间:");
                                ui.label(
                                    entry
                                        .created
                                        .map(|m| m.format("%Y/%m/%d %H:%M:%S").to_string())
                                        .unwrap_or_else(|| "-".into()),
                                );
                                ui.end_row();

                                ui.strong("属性:");
                                ui.label(format!(
                                    "{}{}",
                                    if entry.readonly { "只读 " } else { "" },
                                    if entry.is_hidden { "隐藏" } else { "正常" }
                                ));
                                ui.end_row();
                            });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button("复制完整路径").clicked() {
                                ctx.copy_text(entry.path.to_string_lossy().to_string());
                            }
                            if ui.button("关闭").clicked() {
                                close = true;
                            }
                        });
                    });
                if close {
                    self.modal = ModalState::None;
                }
            }
            ModalState::SyncCompare {
                left_dir,
                right_dir,
                items,
                mut show_same,
            } => {
                let mut close = false;
                let mut sync_l2r: Option<String> = None;
                let mut sync_r2l: Option<String> = None;
                let mut rescan = false;

                egui::Window::new("目录同步对比 (Sync Compare)")
                    .collapsible(false)
                    .default_width(780.0)
                    .default_height(460.0)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("左: {}", left_dir.display())).small().color(p.text_status));
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("右: {}", right_dir.display())).small().color(p.accent_dest));
                        });
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut show_same, "显示相同项");
                            if ui.button("↻ 重新对比").clicked() {
                                rescan = true;
                            }
                        });
                        ui.separator();

                        let visible: Vec<&SyncDiffItem> = items
                            .iter()
                            .filter(|it| show_same || it.status != SyncStatus::Same)
                            .collect();

                        ui.label(RichText::new(format!("共 {} 项差异", visible.len())).small().color(p.text_secondary));
                        ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                            TableBuilder::new(ui)
                                .striped(true)
                                .column(Column::remainder().at_least(220.0))
                                .column(Column::initial(95.0))
                                .column(Column::initial(95.0))
                                .column(Column::initial(95.0))
                                .column(Column::initial(110.0))
                                .header(20.0, |mut h| {
                                    h.col(|ui| { ui.strong("名称"); });
                                    h.col(|ui| { ui.strong("左侧大小"); });
                                    h.col(|ui| { ui.strong("右侧大小"); });
                                    h.col(|ui| { ui.strong("状态"); });
                                    h.col(|ui| { ui.strong("操作"); });
                                })
                                .body(|body| {
                                    body.rows(22.0, visible.len(), |mut row| {
                                        let it = visible[row.index()];
                                        let (st_txt, st_col) = match it.status {
                                            SyncStatus::LeftOnly => ("仅左侧", p.success),
                                            SyncStatus::RightOnly => ("仅右侧", p.accent_dest),
                                            SyncStatus::LeftNewer => ("左侧较新 →", p.text_status),
                                            SyncStatus::RightNewer => ("← 右侧较新", p.border_active),
                                            SyncStatus::DiffSize => ("大小不同", p.danger),
                                            SyncStatus::Same => ("一致", p.text_secondary),
                                        };
                                        row.col(|ui| {
                                            ui.label(format!("{} {}", if it.is_dir { "📁" } else { "📄" }, it.name));
                                        });
                                        row.col(|ui| {
                                            ui.label(it.left_size.map(crate::fs_ops::format_size).unwrap_or_else(|| "—".into()));
                                        });
                                        row.col(|ui| {
                                            ui.label(it.right_size.map(crate::fs_ops::format_size).unwrap_or_else(|| "—".into()));
                                        });
                                        row.col(|ui| {
                                            ui.colored_label(st_col, st_txt);
                                        });
                                        row.col(|ui| {
                                            if matches!(it.status, SyncStatus::LeftOnly | SyncStatus::LeftNewer | SyncStatus::DiffSize)
                                                && ui.small_button("→右").clicked()
                                            {
                                                sync_l2r = Some(it.name.clone());
                                            }
                                            if matches!(it.status, SyncStatus::RightOnly | SyncStatus::RightNewer | SyncStatus::DiffSize)
                                                && ui.small_button("←左").clicked()
                                            {
                                                sync_r2l = Some(it.name.clone());
                                            }
                                        });
                                    });
                                });
                        });
                        ui.separator();
                        if ui.button("关闭").clicked() {
                            close = true;
                        }
                    });

                if let Some(name) = sync_l2r {
                    let src = left_dir.join(&name);
                    let tx = self.op_tx.clone();
                    self.op_ctrl = OpControl::new();
                    spawn_copy_or_move(vec![src], right_dir.clone(), false, tx, self.op_ctrl.clone());
                    rescan = true;
                }
                if let Some(name) = sync_r2l {
                    let src = right_dir.join(&name);
                    let tx = self.op_tx.clone();
                    self.op_ctrl = OpControl::new();
                    spawn_copy_or_move(vec![src], left_dir.clone(), false, tx, self.op_ctrl.clone());
                    rescan = true;
                }
                if close {
                    self.modal = ModalState::None;
                } else if rescan {
                    let new_items = sync_compare_dirs(&left_dir, &right_dir);
                    self.modal = ModalState::SyncCompare {
                        left_dir,
                        right_dir,
                        items: new_items,
                        show_same,
                    };
                } else {
                    self.modal = ModalState::SyncCompare {
                        left_dir,
                        right_dir,
                        items,
                        show_same,
                    };
                }
            }
            ModalState::DuplicateFinder {
                root,
                groups,
                scanning,
                gen_id,
            } => {
                let mut close = false;
                let mut rescan = false;
                let mut delete_dupes: Option<Vec<PathBuf>> = None;
                let total_wasted: u64 = groups
                    .iter()
                    .map(|g| g.size * g.files.len().saturating_sub(1) as u64)
                    .sum();

                egui::Window::new("重复文件查找器 (逐字节验证 · 后台异步)")
                    .collapsible(false)
                    .default_width(760.0)
                    .default_height(460.0)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("扫描目录: {}", root.display())).small().color(p.text_status));
                            if !scanning && ui.button("重新扫描").clicked() {
                                rescan = true;
                            }
                        });
                        if scanning {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("正在后台扫描并逐字节校验重复文件（界面保持响应）...");
                            });
                            ctx.request_repaint();
                        } else {
                            ui.label(
                                RichText::new(format!(
                                    "共发现 {} 组经逐字节验证的重复文件 · 可回收冗余空间 {}",
                                    groups.len(),
                                    crate::fs_ops::format_size(total_wasted)
                                ))
                                .strong()
                                .color(p.text_primary),
                            );
                        }
                        ui.separator();

                        ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                            if scanning {
                                ui.label("扫描中，请稍候...");
                            } else if groups.is_empty() {
                                ui.label("未发现重复文件。");
                            } else {
                                for (gi, grp) in groups.iter().enumerate() {
                                    ui.label(
                                        RichText::new(format!(
                                            "第 {} 组 · {} × {} 个 (Hash {:016x})",
                                            gi + 1,
                                            crate::fs_ops::format_size(grp.size),
                                            grp.files.len(),
                                            grp.hash
                                        ))
                                        .small()
                                        .strong()
                                        .color(p.text_tab_active),
                                    );
                                    for (fi, f) in grp.files.iter().enumerate() {
                                        ui.horizontal(|ui| {
                                            ui.add_space(12.0);
                                            let tag = if fi == 0 { "[保留]" } else { "[冗余]" };
                                            let col = if fi == 0 { p.success } else { p.danger };
                                            ui.label(RichText::new(tag).small().color(col));
                                            ui.label(RichText::new(f.to_string_lossy()).small());
                                        });
                                    }
                                    ui.add_space(4.0);
                                }
                            }
                        });
                        ui.separator();
                        ui.horizontal(|ui| {
                            if !scanning
                                && !groups.is_empty()
                                && ui
                                    .button(RichText::new("保留每组第1个，其余移至回收站").color(p.danger))
                                    .clicked()
                            {
                                let mut to_del = Vec::new();
                                for g in &groups {
                                    for f in g.files.iter().skip(1) {
                                        to_del.push(f.clone());
                                    }
                                }
                                delete_dupes = Some(to_del);
                            }
                            if ui.button("关闭").clicked() {
                                close = true;
                            }
                        });
                    });

                if let Some(items) = delete_dupes {
                    self.op_ctrl = OpControl::new();
                    spawn_delete(items, true, self.op_tx.clone(), self.op_ctrl.clone());
                    self.modal = ModalState::None;
                } else if rescan {
                    self.bg_gen += 1;
                    let new_gen = self.bg_gen;
                    let tx = self.bg_tx.clone();
                    let r = root.clone();
                    std::thread::spawn(move || {
                        let groups = find_duplicates(&r, 1);
                        let _ = tx.send(BgEvent::DuplicatesReady {
                            gen_id: new_gen,
                            groups,
                        });
                    });
                    self.modal = ModalState::DuplicateFinder {
                        root,
                        groups: Vec::new(),
                        scanning: true,
                        gen_id: new_gen,
                    };
                } else if close {
                    let _ = gen_id;
                    self.modal = ModalState::None;
                }
            }
            ModalState::InstantSearch {
                mut query,
                scope,
                used_everything,
                hits,
                mut searching,
                mut gen_id,
            } => {
                let mut close = false;
                let mut run_search = false;
                let mut jump_to: Option<PathBuf> = None;
                let mut save_to_col = false;

                egui::Window::new("瞬时搜索 (Everything / 后台异步 WalkDir)")
                    .collapsible(false)
                    .default_width(760.0)
                    .default_height(460.0)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("关键词:");
                            let resp = ui.add(
                                TextEdit::singleline(&mut query)
                                    .desired_width(360.0)
                                    .hint_text("输入文件名关键词后回车..."),
                            );
                            if self.modal_needs_focus {
                                resp.request_focus();
                                self.modal_needs_focus = false;
                            }
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                run_search = true;
                            }
                            if ui.button("搜索").clicked() {
                                run_search = true;
                            }
                            if !hits.is_empty() && ui.button("结果存为集合 [Search]").clicked() {
                                save_to_col = true;
                            }
                        });
                        if searching {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("正在后台搜索...");
                            });
                            ctx.request_repaint();
                        } else {
                            ui.label(
                                RichText::new(format!(
                                    "范围: {} · 引擎: {} · 命中 {} 项",
                                    scope.display(),
                                    if used_everything { "Everything (es.exe)" } else { "Rust WalkDir (异步)" },
                                    hits.len()
                                ))
                                .small()
                                .color(p.text_secondary),
                            );
                        }
                        ui.separator();

                        ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                            for h in &hits {
                                ui.horizontal(|ui| {
                                    if h.is_dir {
                                        draw_folder_icon(ui, egui::Color32::from_rgb(0xf6, 0xc9, 0x45));
                                    } else {
                                        draw_file_icon(ui, p.border_active);
                                    }
                                    if ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new(&h.name).strong().color(p.text_primary),
                                            )
                                            .sense(Sense::click()),
                                        )
                                        .on_hover_text("点击跳转到所在目录")
                                        .clicked()
                                    {
                                        jump_to = Some(h.path.clone());
                                    }
                                    ui.label(
                                        RichText::new(if h.is_dir {
                                            String::new()
                                        } else {
                                            crate::fs_ops::format_size(h.size)
                                        })
                                        .small()
                                        .color(p.text_status),
                                    );
                                    ui.label(
                                        RichText::new(h.path.to_string_lossy())
                                            .small()
                                            .color(p.text_secondary),
                                    );
                                });
                            }
                        });
                        ui.separator();
                        if ui.button("关闭").clicked() {
                            close = true;
                        }
                    });

                if run_search && !query.trim().is_empty() {
                    self.bg_gen += 1;
                    gen_id = self.bg_gen;
                    searching = true;
                    let tx = self.bg_tx.clone();
                    let q = query.clone();
                    let sc = scope.clone();
                    std::thread::spawn(move || {
                        let (new_hits, used_es) = search_files(&q, &sc, 300);
                        let _ = tx.send(BgEvent::SearchReady {
                            gen_id,
                            used_everything: used_es,
                            hits: new_hits,
                        });
                    });
                }
                if save_to_col {
                    let paths: Vec<PathBuf> = hits.iter().map(|h| h.path.clone()).collect();
                    self.config.collections.insert("Search".into(), paths);
                    save_config(&self.config);
                    self.open_collection(self.active_pane, "Search".into());
                    self.modal = ModalState::None;
                } else if let Some(target) = jump_to {
                    let side = self.active_pane;
                    let dir = if target.is_dir() {
                        target.clone()
                    } else {
                        target.parent().unwrap_or(&target).to_path_buf()
                    };
                    self.navigate_pane(side, dir, true);
                    self.pane_mut(side).tab_mut().selected.insert(target);
                    self.modal = ModalState::None;
                } else if close {
                    self.modal = ModalState::None;
                } else {
                    self.modal = ModalState::InstantSearch {
                        query,
                        scope,
                        used_everything,
                        hits,
                        searching,
                        gen_id,
                    };
                }
            }
            ModalState::SaveTabGroup { mut name } => {
                let mut close = false;
                let mut confirm = false;
                egui::Window::new("保存双栏标签组 (Tab Group)")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.label("标签组名称:");
                        let resp = ui.text_edit_singleline(&mut name);
                        if self.modal_needs_focus {
                            resp.request_focus();
                            self.modal_needs_focus = false;
                        }
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            confirm = true;
                        }
                        ui.horizontal(|ui| {
                            if ui.button("保存").clicked() {
                                confirm = true;
                            }
                            if ui.button("取消").clicked() {
                                close = true;
                            }
                        });
                    });
                if confirm && !name.trim().is_empty() {
                    let ltabs: Vec<PathBuf> = self.left.tabs.iter().map(|t| t.path.clone()).collect();
                    let rtabs: Vec<PathBuf> = self.right.tabs.iter().map(|t| t.path.clone()).collect();
                    self.config
                        .tab_groups
                        .insert(name.trim().to_string(), (ltabs, rtabs));
                    save_config(&self.config);
                    self.set_status(format!("已保存标签组 [{}]", name.trim()), false);
                    self.modal = ModalState::None;
                } else if close {
                    self.modal = ModalState::None;
                } else {
                    self.modal = ModalState::SaveTabGroup { name };
                }
            }
            ModalState::PieChart { title, breakdown } => {
                let mut close = false;
                let total_bytes: u64 = breakdown.iter().map(|(_, _, s)| *s).sum();
                let palette = [
                    egui::Color32::from_rgb(0x22, 0xa9, 0xff),
                    egui::Color32::from_rgb(0x68, 0xf0, 0x40),
                    egui::Color32::from_rgb(0xff, 0x80, 0x00),
                    egui::Color32::from_rgb(0xff, 0x50, 0xff),
                    egui::Color32::from_rgb(0xff, 0xff, 0x00),
                    egui::Color32::from_rgb(0xff, 0x50, 0x50),
                    egui::Color32::from_rgb(0x30, 0xab, 0x67),
                    egui::Color32::from_rgb(0x90, 0x90, 0xb0),
                ];

                egui::Window::new(format!("文件类型占比 — {}", title))
                    .collapsible(false)
                    .resizable(false)
                    .default_width(520.0)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            // Pure-vector pie chart
                            let (pie_rect, _) = ui.allocate_exact_size(Vec2::new(170.0, 170.0), Sense::hover());
                            let center = pie_rect.center();
                            let radius = 72.0_f32;
                            if total_bytes == 0 {
                                ui.painter().circle_filled(center, radius, p.bg_header);
                            } else {
                                let mut start_angle = -std::f32::consts::FRAC_PI_2;
                                for (idx, (_, _, sz)) in breakdown.iter().take(8).enumerate() {
                                    let frac = *sz as f32 / total_bytes as f32;
                                    let sweep = frac * std::f32::consts::TAU;
                                    let steps = ((sweep / 0.12).ceil() as usize).max(2);
                                    let mut pts = Vec::with_capacity(steps + 2);
                                    pts.push(center);
                                    for s in 0..=steps {
                                        let a = start_angle + sweep * (s as f32 / steps as f32);
                                        pts.push(egui::pos2(
                                            center.x + radius * a.cos(),
                                            center.y + radius * a.sin(),
                                        ));
                                    }
                                    ui.painter().add(egui::Shape::convex_polygon(
                                        pts,
                                        palette[idx % palette.len()],
                                        Stroke::new(0.5_f32, p.bg_base),
                                    ));
                                    start_angle += sweep;
                                }
                                // Donut center cutout
                                ui.painter().circle_filled(center, 26.0, p.bg_header);
                            }

                            ui.vertical(|ui| {
                                ui.strong(format!("总计: {}", crate::fs_ops::format_size(total_bytes)));
                                ui.separator();
                                for (idx, (ext, cnt, sz)) in breakdown.iter().take(8).enumerate() {
                                    let pct = if total_bytes > 0 {
                                        (*sz as f64 / total_bytes as f64) * 100.0
                                    } else {
                                        0.0
                                    };
                                    ui.horizontal(|ui| {
                                        let (sw, _) = ui.allocate_exact_size(Vec2::new(10.0, 10.0), Sense::hover());
                                        ui.painter().rect_filled(sw, 1.0, palette[idx % palette.len()]);
                                        ui.label(
                                            RichText::new(format!(
                                                "{:<8} {:>3} 个 · {:>9} ({:.1}%)",
                                                ext,
                                                cnt,
                                                crate::fs_ops::format_size(*sz),
                                                pct
                                            ))
                                            .monospace()
                                            .small(),
                                        );
                                    });
                                }
                            });
                        });
                        ui.separator();
                        if ui.button("关闭").clicked() {
                            close = true;
                        }
                    });
                if close {
                    self.modal = ModalState::None;
                }
            }
            ModalState::Help => {
                let mut close = false;
                egui::Window::new("快捷键与使用说明")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        let rows = [
                            ("Tab", "切换左/右活动面板"),
                            ("F5 / F6", "复制 / 移动所选项到对侧面板"),
                            ("F7", "在活动面板新建文件夹"),
                            ("F2", "重命名单个项目 / 多个则批量重命名"),
                            ("F8 / Delete", "删除所选项（默认移至回收站）"),
                            ("Ctrl + R", "打开批量重命名器（支持实时预览）"),
                            ("Ctrl + B", "切换平铺视图 (Flat View)"),
                            ("Ctrl + P", "显示 / 隐藏右侧预览窗格"),
                            ("Ctrl + F", "聚焦实时过滤框"),
                            ("Ctrl + L", "聚焦地址栏"),
                            ("Ctrl + T / W", "新建 / 关闭当前面板标签页"),
                            ("Ctrl + H", "显示 / 隐藏隐藏文件"),
                            ("Ctrl + A", "全选当前列表"),
                            ("Space", "计算所选/当前目录文件夹大小"),
                            ("Backspace", "返回上级目录"),
                            ("Enter", "进入文件夹或用系统默认程序打开"),
                        ];
                        egui::Grid::new("help_grid").striped(true).spacing([16.0, 4.0]).show(ui, |ui| {
                            for (k, v) in rows {
                                ui.label(RichText::new(k).monospace().strong().color(p.accent_source));
                                ui.label(v);
                                ui.end_row();
                            }
                        });
                        ui.add_space(8.0);
                        if ui.button("关闭").clicked() {
                            close = true;
                        }
                    });
                if close {
                    self.modal = ModalState::None;
                }
            }
        }
    }
}

impl eframe::App for OpenOpusApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if self.theme_applied_dark != self.config.dark_mode {
            apply_egui_theme(ctx, self.config.dark_mode);
            self.theme_applied_dark = self.config.dark_mode;
        }

        self.poll_op_events();
        self.poll_bg_events(ctx);
        self.handle_shortcuts(ctx);
        self.update_preview_if_needed(ctx);

        let p = ThemePalette::for_mode_with_dopus(self.config.dark_mode, &self.dopus);

        // Handle external files dropped from Windows Explorer / Desktop into active pane
        let ext_dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !ext_dropped.is_empty() {
            let dest_dir = self.pane(self.active_pane).tab().path.clone();
            let is_move = ctx.input(|i| i.modifiers.shift);
            self.op_ctrl = OpControl::new();
            spawn_copy_or_move(ext_dropped, dest_dir, is_move, self.op_tx.clone(), self.op_ctrl.clone());
        }

        // Top Menu Bar (pixel-matched DOpus 13 #001e3c bar)
        egui::TopBottomPanel::top("menubar")
            .frame(
                egui::Frame::new()
                    .fill(p.bg_header)
                    .inner_margin(egui::Margin::symmetric(8, 2)),
            )
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    ui.menu_button("File", |ui| {
                        if ui.button("新建文件夹 (F7)").clicked() {
                            self.trigger_new_folder();
                            ui.close_menu();
                        }
                        if ui.button("新建标签页 (Ctrl+T)").clicked() {
                            let cur = self.pane(self.active_pane).tab().path.clone();
                            self.open_new_tab(self.active_pane, cur);
                            ui.close_menu();
                        }
                        if ui.button("关闭标签页 (Ctrl+W)").clicked() {
                            let idx = self.pane(self.active_pane).active_tab;
                            self.close_tab(self.active_pane, idx);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("退出").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                    ui.menu_button("Edit", |ui| {
                        if ui.button("复制 (F5 / Ctrl+C)").clicked() {
                            self.trigger_copy_or_move(false);
                            ui.close_menu();
                        }
                        if ui.button("移动 (F6 / Ctrl+X)").clicked() {
                            self.trigger_copy_or_move(true);
                            ui.close_menu();
                        }
                        if ui.button("重命名 (F2)").clicked() {
                            self.trigger_rename();
                            ui.close_menu();
                        }
                        if ui.button("批量重命名 (Ctrl+R)").clicked() {
                            self.trigger_batch_rename();
                            ui.close_menu();
                        }
                        if ui.button("删除 (F8 / Del)").clicked() {
                            self.trigger_delete();
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("全选 (Ctrl+A)").clicked() {
                            let tab = self.pane_mut(self.active_pane).tab_mut();
                            let all: HashSet<PathBuf> = tab
                                .filtered_indices
                                .iter()
                                .map(|&idx| tab.entries[idx].path.clone())
                                .collect();
                            tab.selected = all;
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("Tools", |ui| {
                        if ui.button("瞬时搜索 / Everything (Ctrl+Shift+F)").clicked() {
                            self.trigger_instant_search();
                            ui.close_menu();
                        }
                        if ui.button("重复文件查找 (Ctrl+Shift+D)").clicked() {
                            self.trigger_duplicate_finder();
                            ui.close_menu();
                        }
                        if ui.button("目录同步对比 (Ctrl+S)").clicked() {
                            self.trigger_sync_compare();
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.menu_button("文件集合 (Collections)", |ui| {
                            if ui.button("打开集合 [Marked]").clicked() {
                                self.open_collection(self.active_pane, "Marked".into());
                                ui.close_menu();
                            }
                            let names: Vec<String> = self.config.collections.keys().cloned().collect();
                            for name in names {
                                if name == "Marked" {
                                    continue;
                                }
                                if ui.button(format!("打开集合 [{}]", name)).clicked() {
                                    self.open_collection(self.active_pane, name);
                                    ui.close_menu();
                                }
                            }
                            if ui.button("清空集合 [Marked]").clicked() {
                                self.config.collections.remove("Marked");
                                save_config(&self.config);
                                ui.close_menu();
                            }
                        });
                        ui.menu_button("标签组 (Tab Groups)", |ui| {
                            if ui.button("保存当前双栏为标签组...").clicked() {
                                self.modal_needs_focus = true;
                                self.modal = ModalState::SaveTabGroup {
                                    name: "工作区1".into(),
                                };
                                ui.close_menu();
                            }
                            ui.separator();
                            let gnames: Vec<String> = self.config.tab_groups.keys().cloned().collect();
                            for gname in gnames {
                                if ui.button(format!("载入 [{}]", gname)).clicked() {
                                    if let Some((ltabs, rtabs)) = self.config.tab_groups.get(&gname).cloned() {
                                        let show_h = self.config.show_hidden;
                                        if !ltabs.is_empty() {
                                            self.left.tabs.clear();
                                            for p in ltabs {
                                                let id = self.next_tab_id;
                                                self.next_tab_id += 1;
                                                let mut t = TabState::new(id, p);
                                                Self::load_tab_entries(&mut t, show_h);
                                                self.left.tabs.push(t);
                                            }
                                            self.left.active_tab = 0;
                                        }
                                        if !rtabs.is_empty() {
                                            self.right.tabs.clear();
                                            for p in rtabs {
                                                let id = self.next_tab_id;
                                                self.next_tab_id += 1;
                                                let mut t = TabState::new(id, p);
                                                Self::load_tab_entries(&mut t, show_h);
                                                self.right.tabs.push(t);
                                            }
                                            self.right.active_tab = 0;
                                        }
                                        self.set_status(format!("已载入标签组 [{}]", gname), false);
                                    }
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.separator();
                        if ui.button("打包为 ZIP").clicked() {
                            self.trigger_archive_zip();
                            ui.close_menu();
                        }
                        if ui.button("计算目录大小 (Space)").clicked() {
                            self.calc_selected_folder_sizes();
                            ui.close_menu();
                        }
                        if ui.button("在此处打开 PowerShell (Ctrl+E)").clicked() {
                            let cur = self.pane(self.active_pane).tab().path.clone();
                            open_terminal_at(&cur);
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("View", |ui| {
                        if ui.button("双栏 / 单栏").clicked() {
                            self.config.dual_pane = !self.config.dual_pane;
                            save_config(&self.config);
                            ui.close_menu();
                        }
                        if ui.button("目录树").clicked() {
                            self.config.show_tree = !self.config.show_tree;
                            save_config(&self.config);
                            ui.close_menu();
                        }
                        if ui.button("预览窗格 (Ctrl+P)").clicked() {
                            self.config.show_preview = !self.config.show_preview;
                            save_config(&self.config);
                            ui.close_menu();
                        }
                        if ui.button("平铺视图 (Ctrl+B)").clicked() {
                            self.toggle_flat_view();
                            ui.close_menu();
                        }
                        if ui.button("显示/隐藏隐藏文件 (Ctrl+H)").clicked() {
                            self.config.show_hidden = !self.config.show_hidden;
                            self.refresh_pane(PaneSide::Left);
                            self.refresh_pane(PaneSide::Right);
                            save_config(&self.config);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("切换深浅色主题").clicked() {
                            self.config.dark_mode = !self.config.dark_mode;
                            save_config(&self.config);
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("Help", |ui| {
                        if ui.button("快捷键列表 (F1)").clicked() {
                            self.modal = ModalState::Help;
                            ui.close_menu();
                        }
                    });
                });
            });

        // Top toolbar
        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::new()
                    .fill(p.bg_header)
                    .inner_margin(egui::Margin::symmetric(8, 6)),
            )
            .show(ctx, |ui| {
                self.render_toolbar(ui, &p);
            });

        // Bottom progress bar only shown when background op runs or error occurs
        if self.active_op.is_some() || self.status_is_error {
            egui::TopBottomPanel::bottom("statusbar")
                .frame(
                    egui::Frame::new()
                        .fill(p.bg_statusbar)
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .inner_margin(egui::Margin::symmetric(8, 3)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(op) = &self.active_op {
                            let frac = op.current as f32 / op.total.max(1) as f32;
                            let is_paused = self.op_ctrl.paused.load(std::sync::atomic::Ordering::Relaxed);
                            ui.add(
                                egui::ProgressBar::new(frac)
                                    .desired_width(180.0)
                                    .text(format!(
                                        "{}{} {}/{}",
                                        if is_paused { "[已暂停] " } else { "" },
                                        op.label,
                                        op.current,
                                        op.total
                                    )),
                            );
                            if ui.small_button(if is_paused { "继续" } else { "暂停" }).clicked() {
                                self.op_ctrl.paused.store(!is_paused, std::sync::atomic::Ordering::Relaxed);
                            }
                            if ui.small_button("取消").clicked() {
                                self.op_ctrl.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
                                self.op_ctrl.paused.store(false, std::sync::atomic::Ordering::Relaxed);
                            }
                            ui.label(RichText::new(&op.current_file).small().color(p.text_status));
                            ctx.request_repaint();
                        } else {
                            ui.label(RichText::new(&self.status_message).small().color(p.danger));
                        }
                    });
                });
        }

        // Left collapsible sidebar
        if self.config.show_tree {
            egui::SidePanel::left("sidebar")
                .resizable(true)
                .default_width(210.0)
                .min_width(150.0)
                .frame(egui::Frame::new().fill(p.bg_panel).inner_margin(6.0))
                .show(ctx, |ui| {
                    self.render_sidebar(ui, &p);
                });
        }

        // Right collapsible preview pane
        if self.config.show_preview {
            egui::SidePanel::right("preview")
                .resizable(true)
                .default_width(300.0)
                .min_width(200.0)
                .frame(egui::Frame::new().fill(p.bg_preview).inner_margin(8.0))
                .show(ctx, |ui| {
                    self.render_preview_pane(ui, &p);
                });
        }

        // Center Dual/Single Pane Lister (edge-to-edge like Directory Opus)
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg_base).inner_margin(0.0))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(2.0, 0.0);
                if self.config.dual_pane {
                    ui.columns(2, |cols| {
                        self.render_pane(&mut cols[0], PaneSide::Left, &p);
                        self.render_pane(&mut cols[1], PaneSide::Right, &p);
                    });
                } else {
                    let side = self.active_pane;
                    self.render_pane(ui, side, &p);
                }
            });

        self.render_modals(ctx, &p);

        // Floating drag-and-drop badge following cursor
        if let Some((_, ref items)) = self.dragging {
            let is_move = ctx.input(|i| i.modifiers.shift);
            if let Some(pos) = ctx.pointer_hover_pos() {
                let label = if is_move {
                    format!("移动 {} 项 (Shift)", items.len())
                } else {
                    format!("复制 {} 项 (按住 Shift 移动)", items.len())
                };
                egui::Area::new(egui::Id::new("drag_badge"))
                    .fixed_pos(pos + egui::vec2(14.0, 14.0))
                    .order(egui::Order::Tooltip)
                    .interactable(false)
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(p.bg_row_selected)
                            .stroke(Stroke::new(1.0_f32, p.border_active))
                            .corner_radius(3.0)
                            .inner_margin(egui::Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(RichText::new(label).small().color(egui::Color32::WHITE));
                            });
                    });
            }
            if ctx.input(|i| i.pointer.any_released()) {
                self.dragging = None;
            }
        }
    }
}


