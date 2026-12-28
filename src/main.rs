#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod dopus_config;
mod fs_ops;
mod icons;
mod models;
mod shell_icons;
mod theme;

use app::OpenOpusApp;
use eframe::egui;
use std::fs;

fn log_and_show_error(title: &str, msg: &str) {
    let log_path = std::env::temp_dir().join("open-opus-crash.log");
    let _ = fs::write(&log_path, format!("{}\n\n{}", title, msg));

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(
                hwnd: *mut std::ffi::c_void,
                lp_text: *const u16,
                lp_caption: *const u16,
                u_type: u32,
            ) -> i32;
        }
        let full = format!("{}\n\nCrash log saved to:\n{}", msg, log_path.display());
        let mut text_w: Vec<u16> = std::ffi::OsStr::new(&full).encode_wide().collect();
        text_w.push(0);
        let mut cap_w: Vec<u16> = std::ffi::OsStr::new(title).encode_wide().collect();
        cap_w.push(0);
        unsafe {
            MessageBoxW(std::ptr::null_mut(), text_w.as_ptr(), cap_w.as_ptr(), 0x10);
        }
    }
}

fn setup_cjk_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = fs::read(path) {
            fonts
                .font_data
                .insert("cjk".to_owned(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("cjk".to_owned());
            break;
        }
    }
    ctx.set_fonts(fonts);
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        log_and_show_error("OpenOpus 启动/运行异常", &info.to_string());
    }));

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OpenOpus — 开源 Rust 双栏文件管理器")
            .with_inner_size([1360.0, 820.0])
            .with_min_inner_size([860.0, 520.0]),
        ..Default::default()
    };

    if let Err(err) = eframe::run_native(
        "OpenOpus",
        options,
        Box::new(|cc| {
            setup_cjk_fonts(&cc.egui_ctx);
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(OpenOpusApp::new(cc)))
        }),
    ) {
        log_and_show_error(
            "OpenOpus 无法启动 (渲染后端初始化失败)",
            &format!("{}", err),
        );
    }
}
