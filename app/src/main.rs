//! Silverfox: your photo, on film. `silverfox [PHOTO]`

#![windows_subsystem = "windows"]

mod app;
mod camera;
mod film;
mod kit;
mod moment;
mod skin;
mod words;
mod work;

use eframe::egui::{Context, FontData, FontDefinitions, FontFamily, FontTweak, ViewportBuilder, epaint::text::VariationCoords};
use silverfox_core::Library;
use std::{env, fs, path::PathBuf, sync::Arc};

/// The folder with the films: next to the program, or where it is started from while developing.
fn profiles() -> PathBuf {
    let beside = env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("profiles")));
    beside.filter(|p| p.is_dir()).unwrap_or_else(|| "profiles".into())
}

/// Windows' own fonts: Bahnschrift, drawn after road signs and instrument panels, and Malgun Gothic for Korean.
fn fonts(ctx: &Context) {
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

/// The program has no console, so what went wrong is left in a file that can be sent.
fn note_errors() {
    std::panic::set_hook(Box::new(|e| {
        let _ = fs::write(env::temp_dir().join("silverfox-error.txt"), format!("Silverfox {}\n{e}\n{}", env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture()));
    }));
}

fn main() -> eframe::Result {
    note_errors();
    let open = env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_title("Silverfox").with_app_id("silverfox").with_inner_size([1440.0, 900.0]).with_min_inner_size([1180.0, 720.0]).with_drag_and_drop(true),
        centered: true,
        ..Default::default()
    };
    let done = eframe::run_native(
        "silverfox",
        options,
        Box::new(move |cc| {
            fonts(&cc.egui_ctx);
            let gpu = cc.wgpu_render_state.as_ref();
            if let Some(gpu) = gpu {
                skin::install(gpu);
            }
            Ok(Box::new(app::App::new(&cc.egui_ctx, gpu, Library::load(&profiles()), open)))
        }),
    );
    if let Err(e) = &done {
        let _ = fs::write(env::temp_dir().join("silverfox-error.txt"), format!("The window could not open: {e}"));
    }
    done
}
