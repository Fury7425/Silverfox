# Silverfox

Simulates photographic film physically: scene light as spectra, exposure of each emulsion layer, light scatter and halation, development with layer interaction, grain, dyes, printing and viewing. No LUTs, no filters. The full design is in [docs/FILM_SIM_SPEC.md](docs/FILM_SIM_SPEC.md).

The engine and a command-line program exist. The desktop app does not yet.

## Use

```
silverfox-cli list
silverfox-cli render photo.nef out.jpg --film kodak_portra_400
silverfox-cli render photo.nef out.tif --film kodak_tri_x_400 --filter Red25 --grade 4
```

Run it next to the `profiles` folder. Without arguments it prints all options.

## What is measured and what is estimated

| Part | Source |
|---|---|
| Colour film and paper curves, sensitivities, dyes | Manufacturer sheets, through spektrafilm |
| Black-and-white curves, push curves, sensitivities | Kodak and Ilford sheets, read from the PDF's vector paths |
| Tri-X and T-MAX grain and sharpness | Published granularity and MTF |
| Colour film grain, halation strength, layer interaction | Starting estimates |
| "Lab scan (generic)", "500T without rem-jet" | Designed for Silverfox, not fitted to a real scanner or film |

## Where this differs from the spec

- **Print balance** is solved as one exposure offset per paper layer, not as lamp time plus yellow and magenta filters. The paper curves in use are already centred on a printed mid grey, so absolute filter numbers cannot be recovered. The yellow and magenta controls still act as real filters.
- **Layer interaction** is scaled down for steep films. The spec's 0.15 assumes a slope of 0.58 and is unstable for slides.
- **Partly clipped RAW highlights** are rebuilt from the channels that are not clipped.
- **"Print neutral for"** is new: daylight, the film's own light, or the light the camera measured. Daylight is the default, so tungsten film does not turn daylight photos blue.
- **Colour negative films** use the generic lab scan by default. The papers are a choice.

Not built yet: scene light chosen by the user (4.1), viewing under anything but D50, crystal counting at extreme enlargement (4.5), and the calibration fitting in section 7.

## Develop

- `core/`: the engine (Rust). `cargo test --release` runs the checks from section 8 of the spec. GitHub Actions builds the Windows program.
- `filmprof/`: builds the profiles (Python with numpy, scipy, Pillow). `from_spektrafilm.py`, `from_sheets.py` and `scan_profile.py` write `profiles/`, `make_data.py` writes the CIE table. `from_sheets.py` needs the PDFs, which are not in the repo.
- `filmprof/reference.py`: an independent, slow version of the whole simulation. `python filmprof/reference.py vectors` writes the numbers the Rust tests compare against.
