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
use std::sync::Arc;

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

fn probe_wgpu_adapters() -> (usize, String) {
    use eframe::wgpu::{Backends, Instance, InstanceDescriptor, InstanceFlags};
    let inst = Instance::new(&InstanceDescriptor {
        backends: Backends::DX12 | Backends::VULKAN | Backends::GL,
        flags: InstanceFlags::empty(),
        ..Default::default()
    });
    let adapters = inst.enumerate_adapters(Backends::DX12 | Backends::VULKAN | Backends::GL);
    let summary = if adapters.is_empty() {
        "none".to_string()
    } else {
        adapters
            .iter()
            .map(|a| {
                let info = a.get_info();
                format!("{} ({:?}/{:?})", info.name, info.backend, info.device_type)
            })
            .collect::<Vec<_>>()
            .join("; ")
    };
    (adapters.len(), summary)
}

fn build_wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::wgpu::{Backends, DeviceType, InstanceDescriptor, InstanceFlags};

    let mut cfg = eframe::egui_wgpu::WgpuConfiguration::default();
    cfg.wgpu_setup = eframe::egui_wgpu::WgpuSetup::CreateNew(
        eframe::egui_wgpu::WgpuSetupCreateNew {
            instance_descriptor: InstanceDescriptor {
                backends: Backends::DX12 | Backends::VULKAN | Backends::GL,
                flags: InstanceFlags::empty(),
                ..Default::default()
            },
            native_adapter_selector: Some(Arc::new(|adapters, surface| {
                let compatible: Vec<_> = adapters
                    .iter()
                    .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
                    .collect();

                let picked = compatible
                    .iter()
                    .find(|a| a.get_info().device_type == DeviceType::DiscreteGpu)
                    .or_else(|| {
                        compatible
                            .iter()
                            .find(|a| a.get_info().device_type == DeviceType::IntegratedGpu)
                    })
                    .or_else(|| {
                        compatible
                            .iter()
                            .find(|a| a.get_info().device_type == DeviceType::VirtualGpu)
                    })
                    .or_else(|| {
                        compatible
                            .iter()
                            .find(|a| a.get_info().device_type == DeviceType::Cpu)
                    })
                    .or_else(|| compatible.first());

                if let Some(adapter) = picked {
                    Ok((*adapter).clone())
                } else {
                    Err(format!(
                        "No compatible graphics adapter found (scanned {} adapter(s))",
                        adapters.len()
                    ))
                }
            })),
            ..Default::default()
        },
    );
    cfg
}

fn load_app_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/logo.png");
    let img = image::load_from_memory(bytes).ok()?;
    let resized = img
        .resize_exact(128, 128, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    let (width, height) = resized.dimensions();
    Some(egui::IconData {
        rgba: resized.into_raw(),
        width,
        height,
    })
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        log_and_show_error("OpenOpus 启动/运行异常", &info.to_string());
    }));

    // Pre-flight probe BEFORE creating the winit EventLoop (only one EventLoop allowed per process on Windows).
    let (adapter_count, adapter_summary) = probe_wgpu_adapters();
    let use_wgpu = adapter_count > 0;

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("OpenOpus — 开源 Rust 双栏文件管理器")
        .with_inner_size([1360.0, 820.0])
        .with_min_inner_size([860.0, 520.0]);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        renderer: if use_wgpu {
            eframe::Renderer::Wgpu
        } else {
            eframe::Renderer::Glow
        },
        hardware_acceleration: if use_wgpu {
            eframe::HardwareAcceleration::Preferred
        } else {
            eframe::HardwareAcceleration::Off
        },
        wgpu_options: build_wgpu_options(),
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
            &format!(
                "Selected backend: {}\nWGPU probe ({} adapter(s)): {}\n\nError:\n{}\n\n提示: 如果你在无直通显卡的 PVE/Hyper-V 虚拟机中运行，可尝试将显示驱动切换到 VirtIO-GPU，或将 Mesa3D 软件渲染 DLL (opengl32.dll) 放在 exe 同目录。",
                if use_wgpu { "WGPU (DX12/Vulkan/GL)" } else { "Glow (OpenGL fallback)" },
                adapter_count,
                adapter_summary,
                err
            ),
        );
    }
}
