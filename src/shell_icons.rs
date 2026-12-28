use eframe::egui::{self, ColorImage, TextureHandle};
use std::collections::HashMap;
use std::path::Path;

/// Caches real native Windows Shell icons (16x16 RGBA) extracted via Win32 SHGetFileInfoW.
/// Zero external crates; gracefully falls back to `None` on non-Windows or any Win32 error.
#[derive(Default)]
pub struct ShellIconCache {
    cache: HashMap<String, Option<TextureHandle>>,
}

impl ShellIconCache {
    pub fn get_icon(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        ext: &str,
        is_dir: bool,
    ) -> Option<TextureHandle> {
        let key = if is_dir {
            "__DIR__".to_string()
        } else {
            let low = ext.to_lowercase();
            // Executables, shortcuts, and icons carry per-file unique icons
            if matches!(low.as_str(), "exe" | "lnk" | "ico" | "msi") {
                format!("path:{}", path.to_string_lossy().to_lowercase())
            } else if low.is_empty() {
                "__FILE__".to_string()
            } else {
                format!("ext:.{}", low)
            }
        };

        if let Some(cached) = self.cache.get(&key) {
            return cached.clone();
        }

        let handle = extract_shell_icon_rgba(path, ext, is_dir).map(|(w, h, rgba)| {
            let img = ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            ctx.load_texture(
                format!("shell_icon_{}", key),
                img,
                egui::TextureOptions::LINEAR,
            )
        });
        self.cache.insert(key, handle.clone());
        handle
    }
}

#[cfg(windows)]
fn extract_shell_icon_rgba(path: &Path, ext: &str, is_dir: bool) -> Option<(usize, usize, Vec<u8>)> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    const SHGFI_ICON: u32 = 0x000000100;
    const SHGFI_SMALLICON: u32 = 0x000000001;
    const SHGFI_USEFILEATTRIBUTES: u32 = 0x000000010;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    const DIB_RGB_COLORS: u32 = 0;
    const BI_RGB: u32 = 0;

    #[repr(C)]
    struct ShFileInfoW {
        h_icon: *mut c_void,
        i_icon: i32,
        dw_attributes: u32,
        sz_display_name: [u16; 260],
        sz_type_name: [u16; 80],
    }

    #[repr(C)]
    struct IconInfo {
        f_icon: i32,
        x_hotspot: u32,
        y_hotspot: u32,
        hbm_mask: *mut c_void,
        hbm_color: *mut c_void,
    }

    #[repr(C)]
    struct Bitmap {
        bm_type: i32,
        bm_width: i32,
        bm_height: i32,
        bm_width_bytes: i32,
        bm_planes: u16,
        bm_bits_pixel: u16,
        bm_bits: *mut c_void,
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetFileInfoW(
            psz_path: *const u16,
            dw_file_attributes: u32,
            psfi: *mut ShFileInfoW,
            cb_file_info: u32,
            u_flags: u32,
        ) -> usize;
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetIconInfo(h_icon: *mut c_void, piconinfo: *mut IconInfo) -> i32;
        fn DestroyIcon(h_icon: *mut c_void) -> i32;
        fn GetDC(h_wnd: *mut c_void) -> *mut c_void;
        fn ReleaseDC(h_wnd: *mut c_void, hdc: *mut c_void) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn GetObjectW(h: *mut c_void, c: i32, pv: *mut c_void) -> i32;
        fn GetDIBits(
            hdc: *mut c_void,
            hbm: *mut c_void,
            start: u32,
            c_lines: u32,
            lpv_bits: *mut c_void,
            lpbmi: *mut BitmapInfoHeader,
            usage: u32,
        ) -> i32;
        fn DeleteObject(ho: *mut c_void) -> i32;
    }

    let low = ext.to_lowercase();
    let per_file = !is_dir && matches!(low.as_str(), "exe" | "lnk" | "ico" | "msi") && path.exists();
    let (query_str, attrs, flags) = if per_file {
        (path.as_os_str().to_os_string(), 0u32, SHGFI_ICON | SHGFI_SMALLICON)
    } else if is_dir {
        (
            std::ffi::OsString::from("folder"),
            FILE_ATTRIBUTE_DIRECTORY,
            SHGFI_ICON | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES,
        )
    } else {
        let dummy = if low.is_empty() {
            "file".to_string()
        } else {
            format!("file.{}", low)
        };
        (
            std::ffi::OsString::from(dummy),
            FILE_ATTRIBUTE_NORMAL,
            SHGFI_ICON | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES,
        )
    };

    let mut wide: Vec<u16> = query_str.encode_wide().collect();
    wide.push(0);

    unsafe {
        let mut sfi: ShFileInfoW = std::mem::zeroed();
        let res = SHGetFileInfoW(
            wide.as_ptr(),
            attrs,
            &mut sfi,
            std::mem::size_of::<ShFileInfoW>() as u32,
            flags,
        );
        if res == 0 || sfi.h_icon.is_null() {
            return None;
        }

        let mut ii: IconInfo = std::mem::zeroed();
        let got_info = GetIconInfo(sfi.h_icon, &mut ii);
        DestroyIcon(sfi.h_icon);
        if got_info == 0 {
            return None;
        }

        let result = (|| -> Option<(usize, usize, Vec<u8>)> {
            if ii.hbm_color.is_null() {
                return None;
            }
            let mut bm: Bitmap = std::mem::zeroed();
            if GetObjectW(
                ii.hbm_color,
                std::mem::size_of::<Bitmap>() as i32,
                &mut bm as *mut Bitmap as *mut c_void,
            ) == 0
            {
                return None;
            }
            let w = bm.bm_width.max(1) as usize;
            let h = bm.bm_height.max(1) as usize;
            if w > 64 || h > 64 {
                return None;
            }

            let mut bmi = BitmapInfoHeader {
                bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                bi_width: w as i32,
                bi_height: -(h as i32), // top-down DIB
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: BI_RGB,
                bi_size_image: 0,
                bi_x_pels_per_meter: 0,
                bi_y_pels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            };

            let mut bgra = vec![0u8; w * h * 4];
            let hdc = GetDC(std::ptr::null_mut());
            let lines = GetDIBits(
                hdc,
                ii.hbm_color,
                0,
                h as u32,
                bgra.as_mut_ptr() as *mut c_void,
                &mut bmi,
                DIB_RGB_COLORS,
            );
            ReleaseDC(std::ptr::null_mut(), hdc);
            if lines == 0 {
                return None;
            }

            // Convert BGRA -> RGBA and handle icons without alpha channel (all alpha == 0)
            let any_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
            for px in bgra.chunks_exact_mut(4) {
                px.swap(0, 2); // B <-> R
                if !any_alpha {
                    px[3] = 255;
                }
            }
            Some((w, h, bgra))
        })();

        if !ii.hbm_color.is_null() {
            DeleteObject(ii.hbm_color);
        }
        if !ii.hbm_mask.is_null() {
            DeleteObject(ii.hbm_mask);
        }
        result
    }
}

#[cfg(not(windows))]
fn extract_shell_icon_rgba(_path: &Path, _ext: &str, _is_dir: bool) -> Option<(usize, usize, Vec<u8>)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_native_shell_icons() {
        let dir_icon = extract_shell_icon_rgba(Path::new(r"C:\"), "", true);
        assert!(dir_icon.is_some(), "should extract Windows folder shell icon");
        let (w, h, rgba) = dir_icon.unwrap();
        assert_eq!(rgba.len(), w * h * 4);
        assert!(w >= 16 && h >= 16);

        let txt_icon = extract_shell_icon_rgba(Path::new("test.txt"), "txt", false);
        assert!(txt_icon.is_some(), "should extract .txt shell icon");
    }
}
