use eframe::egui::Color32;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Clean-room runtime importer for Directory Opus 13 XML config files
/// (prefs.oxc, colorgroups.oxc, foldercolors.oxc, userprefs.oxc).
/// Reads only the user's own local configuration — zero proprietary code or binaries.
#[derive(Debug, Clone, Default)]
pub struct DopusConfig {
    pub loaded_from: Option<PathBuf>,
    pub named_colors_dark: HashMap<String, Color32>,
    pub color_groups: HashMap<String, DopusColorGroup>,
    pub ext_rules: HashMap<String, DopusColorGroup>,
    pub folder_suffix_rules: Vec<(String, DopusColorGroup)>,
    pub drive_rules: HashMap<char, DopusColorGroup>,
    pub date_format: Option<String>,
    pub time_format: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct DopusColorGroup {
    pub fg: Option<Color32>,
    #[allow(dead_code)]
    pub bg: Option<Color32>,
}

impl DopusConfig {
    pub fn default_config_dir() -> PathBuf {
        if let Ok(custom) = std::env::var("OPEN_OPUS_DOPUS_CONFIG") {
            let p = PathBuf::from(custom.trim());
            if p.is_dir() {
                return p;
            }
        }
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("GPSoftware")
            .join("Directory Opus")
            .join("ConfigFiles")
    }

    pub fn load_from_dir(dir: &Path) -> Self {
        let mut cfg = Self::default();
        if !dir.is_dir() {
            return cfg;
        }
        let mut loaded_any = false;

        if let Ok(xml) = fs::read_to_string(dir.join("prefs.oxc")) {
            cfg.parse_prefs_dark_colors(&xml);
            loaded_any = true;
        }
        if let Ok(xml) = fs::read_to_string(dir.join("colorgroups.oxc")) {
            cfg.parse_color_groups(&xml);
            loaded_any = true;
        }
        if let Ok(xml) = fs::read_to_string(dir.join("foldercolors.oxc")) {
            cfg.parse_folder_colors(&xml);
            loaded_any = true;
        }
        if let Ok(xml) = fs::read_to_string(dir.join("userprefs.oxc")) {
            cfg.date_format = extract_tag_text(&xml, "custom_date_format");
            cfg.time_format = extract_tag_text(&xml, "custom_time_format");
            loaded_any = true;
        }

        if loaded_any {
            cfg.loaded_from = Some(dir.to_path_buf());
        }
        cfg
    }

    pub fn get_dark_color(&self, key: &str) -> Option<Color32> {
        self.named_colors_dark.get(key).copied()
    }

    fn parse_prefs_dark_colors(&mut self, xml: &str) {
        let Some(dark_start) = xml.find("<colors_dark") else { return };
        let dark_slice = &xml[dark_start..];
        let dark_end = dark_slice.find("</colors_dark>").unwrap_or(dark_slice.len());
        let block = &dark_slice[..dark_end];
        let Some(nc_start) = block.find("<named_colors") else { return };
        let nc_slice = &block[nc_start..];
        let nc_end = nc_slice.find("/>").unwrap_or(nc_slice.len());
        let attrs = &nc_slice[..nc_end];

        for (k, v) in parse_xml_attrs(attrs) {
            if let Some(col) = parse_hex_color(&v) {
                self.named_colors_dark.insert(k, col);
            }
        }
    }

    fn parse_color_groups(&mut self, xml: &str) {
        for line in xml.lines() {
            let trimmed = line.trim();
            if !trimmed.starts_with("<group ") {
                continue;
            }
            let attrs = parse_xml_attrs(trimmed);
            let Some(id) = attrs.get("id") else { continue };
            let fg = attrs.get("fg").and_then(|s| parse_hex_color(s));
            let bg = attrs.get("bg").and_then(|s| parse_hex_color(s));
            if fg.is_some() || bg.is_some() {
                self.color_groups.insert(id.clone(), DopusColorGroup { fg, bg });
            }
        }
    }

    fn parse_folder_colors(&mut self, xml: &str) {
        let mut cur_color_id: Option<String> = None;
        let mut cur_type: Option<String> = None;

        for line in xml.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("<path ") {
                let attrs = parse_xml_attrs(trimmed);
                cur_color_id = attrs.get("color").cloned();
                cur_type = attrs.get("type").cloned();
            } else if trimmed.starts_with("</path>") {
                cur_color_id = None;
                cur_type = None;
            } else if let Some(path_str) = extract_tag_text(trimmed, "pathstring") {
                let Some(ref cid) = cur_color_id else { continue };
                let Some(&group) = self.color_groups.get(cid) else { continue };

                match cur_type.as_deref() {
                    Some("0") if path_str.len() == 3 && path_str.ends_with(":\\") => {
                        if let Some(ch) = path_str.chars().next() {
                            self.drive_rules.insert(ch.to_ascii_uppercase(), group);
                        }
                    }
                    Some("5") if path_str.starts_with('*') => {
                        let suffix = path_str.trim_start_matches('*').to_lowercase();
                        if !suffix.is_empty() {
                            self.folder_suffix_rules.push((suffix, group));
                        }
                    }
                    Some("10") => {
                        // Extract extensions from regex like (.*)\.(xls|xlsx|csv)$
                        if let Some(start) = path_str.rfind("\\.(") {
                            let rest = &path_str[start + 3..];
                            if let Some(end) = rest.find(')') {
                                for ext in rest[..end].split('|') {
                                    let e = ext.trim().to_lowercase();
                                    if !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()) {
                                        self.ext_rules.insert(e, group);
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

pub fn parse_hex_color(s: &str) -> Option<Color32> {
    let hex = s.trim().strip_prefix('#')?;
    match hex.len() {
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(Color32::from_rgb(r, g, b))
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some(Color32::from_rgba_unmultiplied(r, g, b, a))
        }
        _ => None,
    }
}

fn extract_tag_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{}>", tag);
    let close = format!("</{}>", tag);
    let s = xml.find(&open)? + open.len();
    let e = xml[s..].find(&close)? + s;
    Some(xml[s..e].trim().to_string())
}

fn parse_xml_attrs(tag: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut rest = tag;
    while let Some(eq_pos) = rest.find('=') {
        let before = &rest[..eq_pos];
        let key = before
            .split_whitespace()
            .last()
            .unwrap_or("")
            .trim_start_matches('<')
            .to_string();
        let after_eq = rest[eq_pos + 1..].trim_start();
        if let Some(stripped) = after_eq.strip_prefix('"') {
            if let Some(end_q) = stripped.find('"') {
                let val = stripped[..end_q].to_string();
                if !key.is_empty() {
                    map.insert(key, val);
                }
                rest = &stripped[end_q + 1..];
                continue;
            }
        }
        break;
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_hex_colors() {
        assert_eq!(parse_hex_color("#000a14"), Some(Color32::from_rgb(0x00, 0x0a, 0x14)));
        assert_eq!(parse_hex_color("#0098fd80"), Some(Color32::from_rgba_unmultiplied(0x00, 0x98, 0xfd, 0x80)));
        assert_eq!(parse_hex_color("none"), None);
    }

    #[test]
    fn test_load_real_dopus_config_if_present() {
        let dir = DopusConfig::default_config_dir();
        if dir.is_dir() {
            let cfg = DopusConfig::load_from_dir(&dir);
            assert!(cfg.loaded_from.is_some());
            assert!(cfg.named_colors_dark.contains_key("fd_background_source"));
            assert!(!cfg.color_groups.is_empty());
            assert!(!cfg.ext_rules.is_empty());
            assert!(!cfg.drive_rules.is_empty());
        }
    }
}
