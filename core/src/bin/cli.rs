//! silverfox-cli list | render PHOTO OUT --film ID [--print ID] [--ev N] [--width N] ...

use silverfox_core::{Agitation, Crystals, Filter, Library, Params, Photo, PrintLight, Renderer, bake::Space, export, microscope, render::render_crystals};
use std::{env, path::Path, process::ExitCode, time::Instant};

const HELP: &str = "\
silverfox-cli list
silverfox-cli microscope PHOTO OUT.jpg --film ID --at X,Y     X, Y: place in the photo, 0 to 1
silverfox-cli render PHOTO OUT.jpg|OUT.tif --film ID [options]
  --print ID      print material or scan        --grade N     paper grade, counted from 0
  --dev N         published development, counted from 0
  --developer N   one of the film's developers, counted from 0 (see list)
  --minutes N     development time              --celsius N   developer temperature
  --agitation A   Gentle, Normal or Continuous
  --ev N          film exposure in stops        --meter       expose for mid grey
  --width N       long side of the output       --frame MM    long side of the film frame (36)
  --filter NAME   Yellow8, Red25, Cooling80A... --light NAME  Daylight, Film or Camera
  --grain N  --halation N  --interaction N      multipliers, 1 = the real film
  --recover N     stops added to blown-out lights; 3 to 5 gives lamps at night a real glow
  --brightness N  --yellow N  --magenta N       print controls
  --crop X,Y,W,H  part of the photo, in pixels of the output size
  --crystals      develop every crystal of the film: the exact way, takes minutes
  --cell N        with --crystals: film simulated in cells of N um (1)
  --pixel N       with --crystals: N um of film per output pixel (4)
  --area X,Y,W,H  with --crystals: part of the frame, in mm
  --profiles DIR  default: profiles";

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str);
    let num = |name: &str, default: f64| opt(name).map_or(Ok(default), |v| v.parse().map_err(|_| format!("{name}: {v:?} is not a number")));
    let lib = Library::load(Path::new(opt("--profiles").unwrap_or("profiles")));
    for (file, error) in &lib.errors {
        eprintln!("skipped {file}: {error}");
    }
    match args.first().map(String::as_str) {
        Some("list") => {
            for (title, group) in [("FILMS", &lib.films), ("PRINTS", &lib.prints)] {
                println!("{title}");
                for p in group {
                    let devs: Vec<&str> = p.developments.iter().map(|d| d.name.as_str()).collect();
                    println!("  {:32} {} {} [{}; {}] {}", p.id, p.maker, p.name, p.process, p.quality, devs.join(", "));
                    for (i, b) in p.baths.iter().enumerate() {
                        println!("  {:32}   developer {i}: {}, {} min at {} C", "", b.name, b.minutes, b.celsius);
                    }
                }
            }
            Ok(())
        }
        Some(what @ ("render" | "microscope")) => {
            let (Some(input), Some(output)) = (args.get(1), args.get(2)) else { return Err(HELP.into()) };
            let t = Instant::now();
            let full = Photo::load(Path::new(input))?;
            let mut photo = full.resized(num("--width", 1e9)? as usize);
            eprintln!("loaded {} x {} in {:.2?}, camera light {:?}", full.w, full.h, t.elapsed(), full.light);
            if let Some(c) = opt("--crop") {
                let v: Vec<usize> = c.split(',').filter_map(|v| v.parse().ok()).collect();
                let [x, y, w, h] = v[..] else { return Err("--crop needs X,Y,W,H".into()) };
                photo = photo.crop(x, y, w, h);
            }
            let mut p = Params { film: opt("--film").ok_or(HELP)?.into(), print: opt("--print").map(Into::into), ..Params::default() };
            (p.development, p.grade) = (num("--dev", 0.0)? as usize, num("--grade", 0.0)? as usize);
            p.frame_mm = num("--frame", 36.0)?;
            p.lab.bath = num("--developer", 0.0)? as usize;
            let given = |name: &str| opt(name).map(|_| num(name, 0.0)).transpose();
            (p.lab.minutes, p.lab.celsius) = (given("--minutes")?, given("--celsius")?);
            p.lab.agitation = match opt("--agitation").map(str::to_lowercase).as_deref() {
                None | Some("normal") => Agitation::Normal,
                Some("gentle") => Agitation::Gentle,
                Some("continuous") => Agitation::Continuous,
                Some(v) => return Err(format!("unknown agitation {v}")),
            };
            p.ev = num("--ev", 0.0)? + if args.iter().any(|a| a == "--meter") { photo.metered_ev() } else { 0.0 };
            p.recover = num("--recover", if photo.raw { 0.0 } else { 1.0 })?;
            (p.grain, p.halation, p.interaction) = (num("--grain", 1.0)?, num("--halation", 1.0)?, num("--interaction", 1.0)?);
            (p.brightness, p.yellow, p.magenta, p.black) = (num("--brightness", 0.0)?, num("--yellow", 0.0)?, num("--magenta", 0.0)?, num("--black", 0.0)?);
            if let Some(f) = opt("--filter") {
                p.filter = Filter::ALL.into_iter().find(|x| format!("{x:?}").eq_ignore_ascii_case(f)).ok_or_else(|| format!("unknown filter {f}"))?;
            }
            p.print_light = match opt("--light").map(str::to_lowercase).as_deref() {
                None | Some("daylight") => PrintLight::Daylight,
                Some("film") => PrintLight::Film,
                Some("camera") => PrintLight::Camera,
                Some(v) => return Err(format!("unknown light {v}")),
            };
            if what == "microscope" {
                let v: Vec<f64> = opt("--at").unwrap_or("0.5,0.5").split(',').filter_map(|v| v.parse().ok()).collect();
                let [x, y] = v[..] else { return Err("--at needs X,Y".into()) };
                let s = microscope::look(&lib, &photo, &p, (x, y))?;
                microscope::LEGEND.iter().enumerate().for_each(|(k, t)| eprintln!("{}. {t}", k + 1));
                eprintln!("{} crystals in 30 x 30 um, {} developed", s.crystals, s.developed);
                for (layer, size, photons) in &s.photons {
                    eprintln!("  layer {}: {size:.2} um crystals, the middle one absorbed {photons} photons", layer + 1);
                }
                return export::save(Path::new(output), &s.frame, Space::Srgb, 95);
            }
            if args.iter().any(|a| a == "--crystals") {
                let mut c = Crystals { cell_um: num("--cell", 1.0)?, pixel_um: num("--pixel", 4.0)?, area_mm: None };
                if let Some(a) = opt("--area") {
                    let v: Vec<f64> = a.split(',').filter_map(|v| v.parse().ok()).collect();
                    let [x, y, w, h] = v[..] else { return Err("--area needs X,Y,W,H".into()) };
                    c.area_mm = Some([x, y, w, h]);
                }
                let t = Instant::now();
                let (frame, count) = render_crystals(&lib, photo.view(), &p, Space::Srgb, &c, &|done| eprint!("\r{:3.0} %", done * 100.0))?;
                eprintln!("\r{:.1} billion crystals, {} x {} pixels in {:.1?}", count / 1e9, frame.w, frame.h, t.elapsed());
                return export::save(Path::new(output), &frame, Space::Srgb, 95);
            }
            let mut r = Renderer::new();
            let t = Instant::now();
            r.render(&lib, photo.view(), &p, Space::Srgb)?;
            let first = t.elapsed();
            p.brightness += 1e-6;
            let t = Instant::now();
            let frame = r.render(&lib, photo.view(), &p, Space::Srgb)?;
            eprintln!("rendered {} x {} in {first:.2?}, print change {:.2?}, ev {:+.2}", frame.w, frame.h, t.elapsed(), p.ev);
            export::save(Path::new(output), &frame, Space::Srgb, 95)
        }
        _ => Err(HELP.into()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
