use crate::dopus_config::DopusConfig;
use eframe::egui::{self, Color32, Stroke, Visuals};
use std::path::Path;

pub struct ThemePalette {
    pub bg_base: Color32,
    pub bg_panel: Color32,
    pub bg_panel_dest: Color32,
    pub bg_panel_filtered: Color32,
    pub bg_mod30: Color32,
    pub bg_header: Color32,
    pub bg_table_header: Color32,
    pub bg_row_alt: Color32,
    pub bg_row_selected: Color32,
    pub bg_row_hover: Color32,
    pub bg_statusbar: Color32,
    pub bg_preview: Color32,
    pub bg_tab_active: Color32,
    pub bg_tab_inactive: Color32,
    pub bg_loc_source: Color32,
    pub bg_loc_dest: Color32,
    #[allow(dead_code)]
    pub bg_tree_selected: Color32,
    pub bg_button: Color32,
    pub bg_button_hot: Color32,
    pub border_subtle: Color32,
    pub border_active: Color32,
    pub accent_source: Color32,
    pub accent_dest: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_tab_active: Color32,
    pub text_status: Color32,
    pub text_folder: Color32,
    pub text_exec: Color32,
    pub text_archive: Color32,
    pub text_media: Color32,
    pub text_code: Color32,
    pub danger: Color32,
    pub success: Color32,
    pub grid_line: Color32,
}

impl ThemePalette {
    /// Default dark theme inspired by classic Directory Opus 13 dark layouts (`<colors_dark>`).
    pub fn dark() -> Self {
        Self {
            bg_base: Color32::from_rgb(0x00, 0x0a, 0x14),           // fd_background_source
            bg_panel: Color32::from_rgb(0x00, 0x0a, 0x14),          // fd_background_source
            bg_panel_dest: Color32::from_rgb(0x16, 0x05, 0x02),     // subtle dark dest tint from screenshot
            bg_panel_filtered: Color32::from_rgb(0x23, 0x00, 0x00), // fd_background_source_filtered
            bg_mod30: Color32::from_rgb(0x23, 0x4e, 0x00),          // Mod30days from colorgroups.oxc
            bg_header: Color32::from_rgb(0x00, 0x1e, 0x3c),         // opustoolbar_background
            bg_table_header: Color32::from_rgb(0x00, 0x51, 0xa2),   // vs_header_background
            bg_row_alt: Color32::from_rgb(0x00, 0x12, 0x24),        // subtle zebra stripe
            bg_row_selected: Color32::from_rgb(0xb7, 0x5b, 0x00),   // fd_files_selected_background
            bg_row_hover: Color32::from_rgba_unmultiplied(0x00, 0x65, 0xbf, 0x66), // vs_listview_item_background_hot
            bg_statusbar: Color32::from_rgb(0x00, 0x09, 0x11),      // vs_status_background
            bg_preview: Color32::from_rgb(0x00, 0x17, 0x2e),        // metapane_background
            bg_tab_active: Color32::from_rgb(0x00, 0x51, 0xa2),     // vivid blue active tab from screenshot
            bg_tab_inactive: Color32::from_rgb(0x00, 0x14, 0x28),   // dark inactive tab
            bg_loc_source: Color32::from_rgb(0x00, 0x3c, 0x00),     // locationbar_active_source_background
            bg_loc_dest: Color32::from_rgb(0xbd, 0x5f, 0x00),       // locationbar_active_dest_background
            bg_tree_selected: Color32::from_rgb(0xff, 0x80, 0x00),  // foldertree_sel_background
            bg_button: Color32::from_rgb(0x0d, 0x46, 0x74),         // vs_button_background
            bg_button_hot: Color32::from_rgb(0xbf, 0x60, 0x00),     // vs_button_background_hot
            border_subtle: Color32::from_rgb(0x00, 0x79, 0xca),     // vs_groupbox_border
            border_active: Color32::from_rgb(0x22, 0xa9, 0xff),     // vs_tab_border_selected
            accent_source: Color32::from_rgb(0x18, 0x76, 0xc3),     // lightbulb_source
            accent_dest: Color32::from_rgb(0xff, 0x73, 0x18),       // lightbulb_dest
            text_primary: Color32::from_rgb(0xff, 0xff, 0xff),      // fd_files_unselected_text
            text_secondary: Color32::from_rgb(0xc0, 0xc0, 0xc0),    // GRAYTEXT / secondary
            text_tab_active: Color32::from_rgb(0xf0, 0xec, 0x8f),   // vs_tab_text_selected
            text_status: Color32::from_rgb(0xf0, 0xeb, 0x8e),       // opusstatusbar_text
            text_folder: Color32::from_rgb(0xff, 0xff, 0xff),       // fd_dirs_unselected_text
            text_exec: Color32::from_rgb(0x00, 0xff, 0x00),         // exe/com/jar
            text_archive: Color32::from_rgb(0xff, 0x50, 0x50),      // rar/zip/7z
            text_media: Color32::from_rgb(0xff, 0x50, 0xff),        // avi/mp4/mkv
            text_code: Color32::from_rgb(0xff, 0xff, 0x00),         // c/cpp/pas/php/java
            danger: Color32::from_rgb(0xff, 0x40, 0x40),
            success: Color32::from_rgb(0x9b, 0xd2, 0x2d),           // codeeditor_stringconstant / checkbox glyph
            grid_line: Color32::from_rgba_unmultiplied(0x00, 0x98, 0xfd, 0x80), // exact fd_grid_details_vert from prefs.oxc
        }
    }

    pub fn light() -> Self {
        Self {
            bg_base: Color32::from_rgb(242, 244, 248),
            bg_panel: Color32::from_rgb(255, 255, 255),
            bg_panel_dest: Color32::from_rgb(248, 245, 242),
            bg_panel_filtered: Color32::from_rgb(255, 242, 242),
            bg_mod30: Color32::from_rgb(220, 242, 214),
            bg_header: Color32::from_rgb(236, 240, 246),
            bg_table_header: Color32::from_rgb(218, 230, 245),
            bg_row_alt: Color32::from_rgb(248, 250, 253),
            bg_row_selected: Color32::from_rgb(0x00, 0x78, 0xd4),
            bg_row_hover: Color32::from_rgb(0x8b, 0xc9, 0xf8),
            bg_statusbar: Color32::from_rgb(236, 240, 246),
            bg_preview: Color32::from_rgb(248, 250, 253),
            bg_tab_active: Color32::from_rgb(255, 255, 255),
            bg_tab_inactive: Color32::from_rgb(225, 232, 242),
            bg_loc_source: Color32::from_rgb(210, 238, 210),
            bg_loc_dest: Color32::from_rgb(248, 224, 198),
            bg_tree_selected: Color32::from_rgb(0x00, 0x78, 0xd4),
            bg_button: Color32::from_rgb(225, 232, 242),
            bg_button_hot: Color32::from_rgb(198, 222, 252),
            border_subtle: Color32::from_rgb(200, 210, 225),
            border_active: Color32::from_rgb(0x00, 0x78, 0xd4),
            accent_source: Color32::from_rgb(0x00, 0x78, 0xd4),
            accent_dest: Color32::from_rgb(0xd4, 0x6b, 0x08),
            text_primary: Color32::from_rgb(28, 34, 44),
            text_secondary: Color32::from_rgb(96, 108, 126),
            text_tab_active: Color32::from_rgb(0x00, 0x51, 0xa2),
            text_status: Color32::from_rgb(40, 50, 65),
            text_folder: Color32::from_rgb(186, 122, 16),
            text_exec: Color32::from_rgb(26, 138, 76),
            text_archive: Color32::from_rgb(196, 86, 42),
            text_media: Color32::from_rgb(138, 66, 186),
            text_code: Color32::from_rgb(24, 120, 178),
            danger: Color32::from_rgb(206, 52, 52),
            success: Color32::from_rgb(34, 148, 82),
            grid_line: Color32::from_rgb(220, 228, 238),
        }
    }

    pub fn for_mode(dark_mode: bool) -> Self {
        if dark_mode {
            Self::dark()
        } else {
            Self::light()
        }
    }

    /// Builds the dark theme directly from live Directory Opus XML config when available,
    /// falling back to the snapshot defaults.
    pub fn dark_from_dopus(dopus: &DopusConfig) -> Self {
        let mut t = Self::dark();
        if let Some(c) = dopus.get_dark_color("fd_background_source") {
            t.bg_base = c;
            t.bg_panel = c;
        }
        if let Some(c) = dopus.get_dark_color("fd_background_source_filtered") {
            t.bg_panel_filtered = c;
        }
        if let Some(c) = dopus.get_dark_color("opustoolbar_background") {
            t.bg_header = c;
        }
        if let Some(c) = dopus.get_dark_color("vs_header_background") {
            t.bg_table_header = c;
        }
        if let Some(c) = dopus.get_dark_color("fd_files_selected_background") {
            t.bg_row_selected = c;
        }
        if let Some(c) = dopus.get_dark_color("vs_status_background") {
            t.bg_statusbar = c;
        }
        if let Some(c) = dopus.get_dark_color("metapane_background") {
            t.bg_preview = c;
        }
        if let Some(c) = dopus.get_dark_color("locationbar_active_source_background") {
            t.bg_loc_source = c;
        }
        if let Some(c) = dopus.get_dark_color("locationbar_active_dest_background") {
            t.bg_loc_dest = c;
        }
        if let Some(c) = dopus.get_dark_color("opusstatusbar_text") {
            t.text_status = c;
        }
        if let Some(c) = dopus.get_dark_color("vs_tab_text_selected") {
            t.text_tab_active = c;
        }
        if let Some(c) = dopus.get_dark_color("vs_tab_border_selected") {
            t.border_active = c;
        }
        if let Some(c) = dopus.get_dark_color("fd_grid_details_vert") {
            t.grid_line = c;
        }
        t
    }

    pub fn for_mode_with_dopus(dark_mode: bool, dopus: &DopusConfig) -> Self {
        if dark_mode {
            Self::dark_from_dopus(dopus)
        } else {
            Self::light()
        }
    }

    /// Resolves item foreground color using live DOpus foldercolors.oxc + colorgroups.oxc rules first.
    pub fn entry_color_with_dopus(
        &self,
        path: &Path,
        name: &str,
        is_dir: bool,
        ext: &str,
        dark_mode: bool,
        dopus: &DopusConfig,
    ) -> Color32 {
        if dark_mode && dopus.loaded_from.is_some() {
            if is_dir {
                let ps = path.to_string_lossy();
                if ps.len() == 3 && ps.ends_with(":\\") {
                    if let Some(ch) = ps.chars().next() {
                        if let Some(fg) = dopus.drive_rules.get(&ch.to_ascii_uppercase()).and_then(|g| g.fg) {
                            return fg;
                        }
                    }
                }
                let lower = name.to_lowercase();
                for (suffix, group) in &dopus.folder_suffix_rules {
                    if lower.ends_with(suffix) {
                        if let Some(fg) = group.fg {
                            return fg;
                        }
                    }
                }
            } else if !ext.is_empty() {
                if let Some(fg) = dopus.ext_rules.get(&ext.to_lowercase()).and_then(|g| g.fg) {
                    // Guard against black-on-black invisible filenames in dark mode
                    if (fg.r() as u16 + fg.g() as u16 + fg.b() as u16) > 80 {
                        return fg;
                    }
                }
            }
        }
        self.entry_color(path, name, is_dir, ext, dark_mode)
    }

    /// Extension & folder color classification rules (overridden dynamically when DOpus XML config is present).
    pub fn entry_color(&self, path: &Path, name: &str, is_dir: bool, ext: &str, dark_mode: bool) -> Color32 {
        if !dark_mode {
            return self.ext_color_light(is_dir, ext);
        }

        let lower_name = name.to_lowercase();
        if is_dir {
            // Specific drive colors from foldercolors.oxc
            let path_str = path.to_string_lossy();
            if path_str.len() == 3 && path_str.ends_with(":\\") {
                return match path_str.chars().next().unwrap_or(' ').to_ascii_uppercase() {
                    'A' | 'N' => Color32::from_rgb(0x00, 0xff, 0x00),
                    'B' | 'O' => Color32::from_rgb(0x4d, 0x4d, 0xff),
                    'C' | 'P' => Color32::from_rgb(0xff, 0x50, 0x50),
                    'D' | 'Q' => Color32::from_rgb(0xff, 0x80, 0x00),
                    'E' | 'R' => Color32::from_rgb(0xff, 0x30, 0x80),
                    'F' | 'S' => Color32::from_rgb(0x8f, 0x40, 0xff),
                    'G' | 'T' => Color32::from_rgb(0x40, 0x9f, 0xff),
                    'H' | 'U' => Color32::from_rgb(0xff, 0xff, 0x00),
                    'I' | 'V' => Color32::from_rgb(0xff, 0xff, 0xff),
                    'J' | 'W' => Color32::from_rgb(0xff, 0x50, 0xff),
                    'K' | 'X' => Color32::from_rgb(0x00, 0xff, 0x80),
                    'L' | 'Y' => Color32::from_rgb(0x80, 0xff, 0x00),
                    'M' | 'Z' => Color32::from_rgb(0x00, 0xff, 0xff),
                    _ => self.text_folder,
                };
            }
            // Specific folder name rules from foldercolors.oxc
            if lower_name.ends_with("temp") {
                return Color32::from_rgb(0xff, 0x40, 0x40);
            }
            if lower_name.ends_with("projects") {
                return Color32::from_rgb(0xff, 0x50, 0x50);
            }
            if lower_name.ends_with("downloads") || lower_name.ends_with("android") {
                return Color32::from_rgb(0xb5, 0xff, 0x6a);
            }
            if lower_name.ends_with("books") {
                return Color32::from_rgb(0xf6, 0x60, 0x05);
            }
            if lower_name.ends_with("games") || lower_name.ends_with("java") {
                return Color32::from_rgb(0x40, 0x9f, 0xff);
            }
            if lower_name.ends_with("electronics") {
                return Color32::from_rgb(0x6a, 0xb5, 0xff);
            }
            if lower_name.ends_with("arduino") {
                return Color32::from_rgb(0x00, 0xff, 0xff);
            }
            if lower_name.ends_with("linux") {
                return Color32::from_rgb(0xff, 0xff, 0xff);
            }
            if lower_name.contains("movie") {
                return Color32::from_rgb(0xff, 0x50, 0xff);
            }
            if lower_name.contains("torrent") {
                return Color32::from_rgb(0x00, 0xff, 0x00);
            }
            if lower_name.starts_with("program files") {
                return Color32::from_rgb(0xa3, 0x46, 0xff);
            }
            if lower_name.starts_with("config.msi")
                || lower_name.starts_with("perflogs")
                || lower_name.starts_with("system volume information")
                || lower_name.contains("recycle")
            {
                return Color32::from_rgb(0x70, 0x70, 0x70);
            }
            return self.text_folder;
        }

        // File extension rules from colorgroups.oxc + foldercolors.oxc
        match ext.to_lowercase().as_str() {
            "xls" | "xlsx" | "csv" | "cvs" => Color32::from_rgb(0x30, 0xab, 0x67), // Application-EXCEL
            "doc" | "docx" | "rtf" => Color32::from_rgb(0x3d, 0x75, 0xc9),         // Application-Word
            "pdf" => Color32::from_rgb(0xf6, 0x60, 0x05),                          // Application-PDF
            "ppt" | "pptx" => Color32::from_rgb(0xd1, 0x44, 0x24),                 // Application-PowerPoint
            "accdb" | "mdb" | "db" | "sql" | "log" => Color32::from_rgb(0xcf, 0x6d, 0x70), // Application-Access
            "psd" | "mode" => Color32::from_rgb(0x28, 0xc9, 0xff),                 // Application-Ps
            "ai" | "mp3" => Color32::from_rgb(0xff, 0xad, 0x1b),                   // Application-Ai
            "png" | "py" => Color32::from_rgb(0xff, 0xcf, 0x01),                   // Application-Br
            "exe" | "com" | "jar" => Color32::from_rgb(0x00, 0xff, 0x00),          // ColorBold-Green
            "bat" | "cmd" | "sh" => Color32::from_rgb(0x6a, 0xff, 0x6a),           // LightBold-Green
            "dll" | "sys" | "dcu" | "o" | "obj" => Color32::from_rgb(0x88, 0x88, 0x88), // Grey (slightly lifted for dark bg)
            "avi" | "mpg" | "mkv" | "mp4" | "flv" | "wmv" | "mov" | "asf" => {
                Color32::from_rgb(0xff, 0x50, 0xff) // ColorBold-Magenta
            }
            "eps" | "wav" | "gho" => Color32::from_rgb(0xff, 0xff, 0x6a),          // LightBold-Yellow
            "gif" | "swf" | "xml" | "fxml" | "img" | "vmdk" => Color32::from_rgb(0xff, 0xb5, 0x6a),
            "html" | "htm" | "url" | "wri" => Color32::from_rgb(0x6a, 0xb5, 0xff),
            "h" | "jpg" | "jpeg" | "dfm" => Color32::from_rgb(0xff, 0x6a, 0xb5),
            "iso" | "dmg" | "nrg" => Color32::from_rgb(0xff, 0x80, 0x00),          // ColorBold-Orange
            "js" | "bmp" => Color32::from_rgb(0x40, 0x9f, 0xff),
            "mid" | "ogg" => Color32::from_rgb(0xb5, 0x6a, 0xff),
            "org" | "old" | "bak" => Color32::from_rgb(0x70, 0x70, 0x70),
            "php" | "pas" | "c" | "cpp" | "c51" | "java" | "rs" | "toml" | "json" | "md" => {
                Color32::from_rgb(0xff, 0xff, 0x00) // ColorBold-Yellow
            }
            "rar" | "zip" | "7z" | "tar" | "arc" | "arj" | "cab" | "z" | "tgz" | "bz2" | "gz" => {
                Color32::from_rgb(0xff, 0x50, 0x50) // ColorBold-Red
            }
            "css" | "values" => Color32::from_rgb(0x8b, 0xf5, 0x00),               // Application-Dw
            "ico" | "ttf" | "reg" => Color32::from_rgb(0x00, 0xff, 0xff),          // ColorBold-Cyan
            "ini" | "txt" | "nfo" | "cfg" => Color32::from_rgb(0xff, 0xff, 0xff),  // ColorBold-White
            "apk" => Color32::from_rgb(0xb5, 0xff, 0x6a),
            "vmx" => Color32::from_rgb(0x00, 0xff, 0x80),
            "3ds" | "max" | "mel" => Color32::from_rgb(0x6a, 0xff, 0xb5),
            _ => self.text_primary,
        }
    }

    fn ext_color_light(&self, is_dir: bool, ext: &str) -> Color32 {
        if is_dir {
            return self.text_folder;
        }
        match ext.to_lowercase().as_str() {
            "exe" | "msi" | "bat" | "cmd" | "ps1" | "sh" => self.text_exec,
            "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" => self.text_archive,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "mp4" | "mkv" | "mp3"
            | "flac" | "wav" => self.text_media,
            "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "json" | "toml" | "yaml" | "yml" | "md"
            | "html" | "css" | "sql" | "c" | "cpp" | "h" | "go" | "java" => self.text_code,
            _ => self.text_primary,
        }
    }
}

pub fn apply_egui_theme(ctx: &egui::Context, dark_mode: bool) {
    let p = ThemePalette::for_mode(dark_mode);
    let mut visuals = if dark_mode {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.window_fill = p.bg_header;
    visuals.panel_fill = p.bg_base;
    visuals.faint_bg_color = p.bg_row_alt;
    visuals.extreme_bg_color = p.bg_panel;
    visuals.selection.bg_fill = p.bg_row_selected;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.border_active);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.bg_fill = p.bg_button;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.bg_fill = p.bg_button_hot;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_active);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.active.bg_fill = p.bg_row_selected;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.border_active);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_tab_active);
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    ctx.set_visuals(visuals);

    // Pixel-matched DOpus 13 menu bar & toolbar spacing
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(4.0, 2.0);
    style.spacing.button_padding = egui::vec2(6.0, 2.0);
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.spacing.scroll.bar_width = 7.0;
    // Prevent I-beam text cursor on folder/file names, tabs, and labels (native arrow cursor like DOpus!)
    style.interaction.selectable_labels = false;
    ctx.set_style(style);
}
