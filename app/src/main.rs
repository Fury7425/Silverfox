//! Silverfox: your photo, on film. `silverfox [PHOTO]`

#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod camera;
mod film;
mod kit;
mod moment;
mod skin;
mod words;
mod work;

use eframe::egui::{Context, FontDefinitions, FontFamily, IconData, ViewportBuilder};
use silverfox_core::Library;
use std::{env, path::{Path, PathBuf}, sync::Arc};
#[cfg(windows)]
use std::fs;

/// Prefer the portable bundle, then a Linux installation under the same prefix.
fn installed_profiles(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let beside = dir.join("profiles");
    if beside.is_dir() {
        return Some(beside);
    }
    #[cfg(target_os = "linux")]
    if dir.ends_with("bin") {
        let shared = dir.parent()?.join("share/silverfox/profiles");
        if shared.is_dir() {
            return Some(shared);
        }
    }
    None
}

fn profiles() -> PathBuf {
    env::current_exe().ok().as_deref().and_then(installed_profiles).unwrap_or_else(|| "profiles".into())
}

/// Keep both names used by the controls. eframe supplies system fallback for Korean.
#[cfg(not(windows))]
fn fonts(ctx: &Context) {
    let mut all = FontDefinitions::default();
    for family in ["medium", "semibold"] {
        let usual = all.families[&FontFamily::Proportional].clone();
        all.families.insert(FontFamily::Name(family.into()), usual);
    }
    ctx.set_fonts(all);
}

/// Windows' own fonts: Bahnschrift, drawn after road signs and instrument panels, and Malgun Gothic for Korean.
#[cfg(windows)]
fn fonts(ctx: &Context) {
    use eframe::egui::{FontData, FontTweak, epaint::text::VariationCoords};
    let folder = PathBuf::from(env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into())).join("Fonts");
    let mut all = FontDefinitions::default();
    let usual = all.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (family, weight, korean) in [("medium", 450.0, "malgun.ttf"), ("semibold", 600.0, "malgunbd.ttf")] {
        let mut names = Vec::new();
        if let Ok(bytes) = fs::read(folder.join("bahnschrift.ttf")) {
            let name = format!("bahnschrift {family}");
            let tweak = FontTweak { coords: VariationCoords::new([(b"wght", weight)]), ..Default::default() };
            all.font_data.insert(name.clone(), Arc::new(FontData::from_owned(bytes).tweak(tweak)));
            names.push(name);
        }
        if let Ok(bytes) = fs::read(folder.join(korean)) {
            all.font_data.insert(korean.into(), Arc::new(FontData::from_owned(bytes)));
            names.push(korean.into());
        }
        names.extend(usual.iter().cloned());
        all.families.insert(FontFamily::Name(family.into()), names);
    }
    // Hints use the window's usual font.
    if let Some(medium) = all.families.get(&FontFamily::Name("medium".into())).cloned() {
        all.families.insert(FontFamily::Proportional, medium);
    }
    ctx.set_fonts(all);
}

/// The Windows program has no console, so leave errors in a file that can be sent.
#[cfg(windows)]
fn note_errors() {
    std::panic::set_hook(Box::new(|e| {
        let _ = fs::write(env::temp_dir().join("silverfox-error.txt"), format!("Silverfox {}\n{e}\n{}", env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture()));
    }));
}

/// The emulsion plates, on a light tile, or on a dark one while the app is dark.
pub fn icon(dark: bool) -> Option<Arc<IconData>> {
    let png: &[u8] = if dark { include_bytes!("../assets/silverfox-dark.png") } else { include_bytes!("../assets/silverfox.png") };
    eframe::icon_data::from_png_bytes(png).ok().map(Arc::new)
}

fn native_options() -> eframe::NativeOptions {
    let mut viewport = ViewportBuilder::default().with_title("Silverfox").with_app_id("silverfox").with_inner_size([1440.0, 900.0]).with_min_inner_size([1180.0, 720.0]).with_drag_and_drop(true);
    if let Some(icon) = icon(false) {
        viewport = viewport.with_icon(icon);
    }
    let mut options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };
    // egui's WebGL limits disable the storage buffers and compute pass used by the film.
    if cfg!(target_os = "linux") && let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        let descriptor = setup.device_descriptor.clone();
        setup.device_descriptor = Arc::new(move |adapter| {
            let mut device = descriptor(adapter);
            if adapter.get_info().backend == eframe::egui_wgpu::wgpu::Backend::Gl {
                device.required_limits = Default::default();
            }
            device
        });
    }
    options
}

fn main() -> eframe::Result {
    #[cfg(windows)]
    note_errors();
    let open = env::args_os().nth(1).map(PathBuf::from);
    let done = eframe::run_native(
        "silverfox",
        native_options(),
        Box::new(move |cc| {
            fonts(&cc.egui_ctx);
            let gpu = cc.wgpu_render_state.as_ref();
            if let Some(gpu) = gpu {
                skin::install(gpu);
            }
            Ok(Box::new(app::App::new(&cc.egui_ctx, gpu, Library::load(&profiles()), open)))
        }),
    );
    #[cfg(windows)]
    if let Err(e) = &done {
        let _ = fs::write(env::temp_dir().join("silverfox-error.txt"), format!("The window could not open: {e}"));
    }
    done
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn portable_profiles_take_priority_over_shared_data() {
    let prefix = tempfile::tempdir().unwrap();
    let exe = prefix.path().join("bin/silverfox");
    let beside = prefix.path().join("bin/profiles");
    let shared = prefix.path().join("share/silverfox/profiles");
    assert_eq!(installed_profiles(&exe), None);
    std::fs::create_dir_all(&shared).unwrap();
    assert_eq!(installed_profiles(&exe), Some(shared));
    std::fs::create_dir_all(&beside).unwrap();
    assert_eq!(installed_profiles(&exe), Some(beside));
}

#[cfg(test)]
mod icon_tests {
    #[test]
    fn both_window_icons_load() {
        for dark in [false, true] {
            let icon = super::icon(dark).expect("the icon in app/assets is a PNG");
            assert_eq!((icon.width, icon.height), (256, 256));
        }
    }
}
