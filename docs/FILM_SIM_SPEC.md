# Film simulation app: implementation spec

Written 2026-12-16 for the agent that will build this. Nothing here has been built or run yet.

## 0. Read this first

**Goal.** A Windows desktop app. The user opens a photo (RAW preferred), picks a film, and gets the image that film would have produced: exposed, developed, printed or scanned. The simulation follows the real physical steps. It is not a LUT pack or a filter.

**Many films, one engine.** The app must cover nearly all ordinary films. So:

- The engine contains **no film names and no film-specific branches**. A film is a data file.
- Adding a film means adding a file to `profiles/`. If a film needs new engine code, it is out of scope unless section 3 says otherwise.
- Print papers, cinema print films and lab scanners use the **same file format and the same code** as films.

**Realistic target.** Hard for most people to tell from a real scan in a side-by-side. Not pixel-identical: emulsion recipes are secret, and an RGB photo has lost most of the light's spectrum.

**Rules for the implementing agent**

1. **Ask the user before running any command, installing anything, or downloading anything on this machine.** Say what and why, and wait for a yes. One yes covers one action. Editing files in this project is fine.
2. Build the CPU engine first. It is the reference. Add GPU code only if measured speed misses the targets in section 8.
3. Every number in this file is tagged where it matters: **[sheet]** from a manufacturer's document, **[eye]** read by eye off a graph, **[start]** a starting guess to tune. Never present [eye] or [start] values as measured.
4. Do not copy code from spektrafilm (GPL-3.0) unless the user agrees to release this app under the GPL. See section 12.

## 1. The physical chain

```
photo (RAW)
  -> scene light, as a spectrum per pixel          4.1
  -> exposure of each emulsion layer               4.2
  -> light scatter and halation inside the film    4.3
  -> development: silver -> dye, layers interact   4.4
  -> grain                                         4.5
  -> finished film = stack of coloured dyes        4.6
        |-- negative: light through it exposes paper / print film, which develops   4.7
        |-- slide: viewed directly
  -> light reflected from print, or through slide  4.8
  -> screen / file
```

What actually happens in colour negative film, and where it is modelled:

| Real process | Model |
|---|---|
| Silver halide crystals, dye-sensitised to blue, green or red, absorb light | Spectral sensitivity per layer (4.2) |
| Light spreads between crystals, and bounces off the back of the film base | Scatter and halation blurs (4.3) |
| Developer reduces exposed crystals; oxidised developer joins with couplers to form dye | Characteristic curve per layer (4.4) |
| DIR couplers release inhibitor that slows nearby development in the same and other layers | Interaction matrix plus diffusion blur (4.4) |
| Coloured (masking) couplers make the orange mask, and are used up where dye forms | Minimum-density spectrum, plus dye spectra that may go slightly negative (4.6) |
| Bleach-fix removes all silver, leaving dye clouds | Grain in dye density (4.5) |

Do **not** simulate reaction kinetics (developer concentrations, diffusion over time). The rates are not published, so it would add free parameters without adding accuracy. The measured curves already contain the end result.

### Invariant that keeps everything calibrated

> **Every spatial or interaction step must leave a large, uniform, neutral patch exactly unchanged.**

Manufacturers measure their curves on large neutral patches, so those curves already include halation, scatter and inhibition. Each step below is normalised so that only edges and colours reveal it. This is the most important test in the project.

## 2. Units and conventions

- Wavelengths: 380 to 780 nm, 5 nm steps, 81 samples. Do not stop at 700: RA-4 paper's red layer peaks near 700 nm and responds to about 740 nm **[eye, E-4021]**.
- Exposure `H` in lux-seconds. `h = log10(H)`. One stop = 0.301.
- Density `D = -log10(transmittance)`.
- All spatial sizes in **micrometres on the film**. Pixel pitch: `px_um = frame_width_mm * 1000 / image_width_px`. A 36 mm frame at 6000 px gives 6 um per pixel. This makes 35mm, 120 and 4x5 differ correctly with no extra code.
- Blurs smaller than 0.3 px are skipped. Image edges are mirrored, so blurs do not darken borders.
- `*` between a kernel and an image means convolution. Kernels sum to 1.
- Scene RGB: linear, Rec.2020 primaries, scaled so that (1,1,1) is a perfect white lit by 5500 K daylight (D55). Mid grey is 0.184.

## 3. Film families

All of these run through the same code. Differences are data.

| Family | Layers | Polarity | Normal output | Notes |
|---|---|---|---|---|
| C-41 colour negative (Portra, Ektar, Gold, UltraMax, Superia...) | 3 | negative | RA-4 paper or lab scanner | Orange mask |
| ECN-2 cinema negative (Vision3) | 3 | negative | Print film (2383) or scan | Rem-jet backing, so very low halation |
| E-6 slide (Ektachrome, Provia, Velvia) | 3 | reversal | Viewed or scanned directly | No mask, high contrast |
| Black and white negative (Tri-X, HP5, T-Max, Delta...) | 1 | negative | B&W paper or scan | Image is silver: nearly flat spectrum |
| Chromogenic B&W (XP2) | 1 | negative | Paper or scan | B&W film with C-41 grain behaviour |

**Films that look odd but still need no new code**

- *Vision3-derived stills films with the rem-jet removed (CineStill type)*: parent profile with much stronger halation and C-41 curves.
- *Kodachrome*: reversal profile with its own dyes and curves.
- *Swapped-colour films (LomoChrome type)*: layers are simply paired with unexpected dyes. The engine must not assume "red layer makes cyan".
- *Tungsten-balanced films*: `balance_illuminant` is set to 3200 K.
- *Push, pull and cross-processing*: extra `development` entries in the profile, when measured curves exist.

**Out of scope: too specific**

- Instant film (Polaroid, Instax): dyes migrate between sheets, plus spread artefacts.
- Colour-screen processes (Autochrome, Dufaycolor): need a filter mosaic.
- Infrared film (Aerochrome, HIE): a normal photo contains no infrared data. Any result would be invented.
- Expired or damaged film: random by nature.
- Fujifilm's fourth colour layer: do not add a layer. Fold its effect into the interaction matrix.

## 4. The simulation, step by step

Notation: film layer `i` (1 or 3 layers), `h_i` log exposure, `p_i` amount of development in density units, `a_i` dye amount, `d_i(λ)` dye spectrum at unit amount.

### 4.1 Photo to scene light

**RAW path**

1. Decode and demosaic to linear camera RGB. Subtract black level, scale to white level. No tone curve, no sharpening, no highlight reconstruction beyond clipping neutrally.
2. White balance with the **fixed D55 multipliers of that camera**, never as-shot or auto. From the camera matrix `C` (XYZ to camera): `wb = 1 / (C · XYZ_D55)`, normalised to green.
3. Apply lens vignetting correction if known.
4. Apply the camera colour profile (section 7.2, or the built-in matrix) to reach XYZ, then Bradford-adapt D55 to D65 and convert to linear Rec.2020. Clamp negatives to 0.

Why fixed daylight: daylight film does not adapt. A tungsten-lit room must arrive orange, because that is what the film saw. Colour correction belongs at the print stage.

**JPEG / PNG / TIFF path.** Undo the transfer curve, convert to linear Rec.2020. Offer one "highlight recovery" slider that multiplies by `1 + (2^stops - 1) * smoothstep(0.6, 1.0, max(rgb))^2`, default 1 stop. Label this path in the UI as less accurate: the camera's own look is baked in.

**RGB to spectrum.** Use the Jakob and Hanika 2019 method. Reference code `rgb2spec` is BSD-3-Clause and supports Rec.2020.

```
x = c0*λ² + c1*λ + c2                 (λ in nm; confirm against the code)
ρ(λ) = 0.5 + 0.5*x / sqrt(1 + x²)
```

Exposure must scale linearly with light, so make the lookup independent of brightness:

```
m = max(r,g,b);  ρ = upsample(rgb * 0.5/m);  Φ(λ) = (m/0.5) * ρ(λ) * L_scene(λ)
```

`L_scene` is D55 by default. Optional advanced setting: if the user says the scene was lit by tungsten, adapt the RGB from that light to neutral, upsample, then multiply by the tungsten spectrum instead. The orange cast is kept, but the spectrum is more truthful. Handle `m = 0`.

**Camera filters** come almost free here: multiply `Φ` by a filter's transmittance (80A, 85B, yellow, orange or red for B&W).

### 4.2 Exposure of each layer

Sheets publish `log10` sensitivity in reciprocal energy units, so integrate power times sensitivity:

```
S_i(λ) = 10^(logS_i(λ))
E_i    = ∫ Φ(λ) S_i(λ) dλ  /  ∫ L_bal(λ) S_i(λ) dλ
h_i    = log10(E_i * H_mid / 0.184) + 0.301 * EV
H_mid  = 10 / ISO   (lux-seconds)
```

- `L_bal` is the light the film's published curves were exposed with: D55 for daylight film, 3200 K for tungsten film. This division means only the **shape** of `S_i` matters, and a neutral subject under the right light gives equal `h_i` in all layers.
- Clamp `E_i` to at least 1e-6 before the log.
- Check for Portra 400: `H_mid` is 0.025, `h = -1.60`. The red curve there reads about 0.82 **[eye]**. Kodak says a grey card should read 0.77 to 0.87 **[sheet]**. They agree, so use this anchor for every film, and override it per profile (`h_mid`) when a sheet states an aim density.

### 4.3 Scatter and halation

> Superseded. Scatter is the measured MTF curve, applied in the Fourier transform together with halation. Halation strength is calculated from what the crystals and the orange mask let through, its shape from the reflection at every angle and repeated bounces. See `core/src/halo.rs` and `halation()` in `filmprof/crystals.py`.

Both act on linear exposure `E_i`, before the log.

```
scatter:   E'  = (1 - s_i) * E + s_i * (K_scat * E)
halation:  E'' = (E' + q_i * (K_hal * E')) / (1 + q_i)
```

The division by `1 + q_i` keeps uniform areas unchanged.

**Scatter.** Gaussian, or a mix of two. Derive it from the sheet's MTF curve (section 6.4). For a Gaussian, `MTF(f) = exp(-2π²σ²f²)`, so 50% response at 50 cycles/mm means σ of about 3.7 um.

**Halation.** Light crosses the emulsion, reflects off the back of the base and returns. For base thickness `t` and refractive index `n`:

```
K_hal(r) ∝ R(θ) * (1 + (r / 2t)²)^-2,   θ = atan(r / 2t)
R(θ) = Fresnel reflectance, and = 1 beyond the critical angle asin(1/n)
```

That gives a ring at `r = 2t * tan(asin(1/n))`: about 150 um for 0.10 mm polyester (n ≈ 1.65), and about 230 um for 0.125 mm acetate (n ≈ 1.48). Fit the kernel once per profile with three non-negative Gaussians, and blur with those.

Strength `q_i` **[start]**: red 0.03, green 0.003, blue 0.001 for ordinary stills film, which are test values used by the spektrafilm author. Red is strongest because that layer sits closest to the base. Near 0 for rem-jet films, 0.1 or more in red for films with it removed. darktable's manual says consumer films such as Gold and UltraMax glow about five times as strongly as Portra or Vision3.

### 4.4 Development and layer interaction

This creates most of the colour character. Three curves are involved, all per layer:

- `P_i(h)`: published development on a **neutral** patch, as dye amount. Comes from the profile builder (section 6).
- `g_i(h')`: the underlying curve **without** inhibition. Computed, never stored by hand.
- `M_ij`: how strongly layer `j`'s development holds back layer `i`, in log-exposure units per unit of density. Diagonal entries act within one layer.

**Compute `g` at load time.** Closed form, no iteration:

```
for h on a fine grid (step 0.01, from -5 to +3):
    h'_i(h) = h - Σ_j M_ij * P_j(h)
    g_i( h'_i(h) ) = P_i(h)          <- resample onto a regular grid
```

`h'_i` must increase with `h`. That holds when `Σ_j M_ij * slope(P_j) < 1`. Reject a profile that breaks it.

**Per image:**

```
p⁰_i   = P_i(h_i)                              first guess, layers independent
inh_j  = K_dir * p⁰_j                          inhibitor spreads through the gelatin
p_i    = g_i( h_i - Σ_j M_ij * inh_j )
```

One pass is enough to start. Allow a second pass (feed `p` back in) and keep it only if it visibly changes strong colours. A uniform neutral patch returns exactly `P_i(h)`.

Why this works: in a red area only one layer develops much. It receives less inhibition from its neighbours than it would in grey, so it develops more, while it holds the others back. Colours separate. At edges the inhibitor is blurred, so contrast rises locally.

**Dye amount**

```
negative:  a_i = p_i
reversal:  a_i = amax_i - p_i        (the first developer uses up the silver; the rest becomes dye)
```

For reversal films, `P_i(h) = amax_i - a_published(h)`, which rises with exposure like a negative. The same code then serves both. `amax_i` is the sum of the curve's sublayer `amount` values, so it needs no extra field.

> Superseded for negative films: `M` is fitted to a measured ColorChecker print (US 5,985,529). See `interaction()` in `filmprof/crystals.py`.

**Starting values [start].** All nine `M_ij = 0.15`, B&W single value 0.10, papers 0. With a neutral slope of 0.58 this raises single-colour contrast about 24% over neutral: `(1 - 0.15*0.58) / (1 - 0.45*0.58)`. `K_dir`: Gaussian with σ of 12 um. The spektrafilm author calls 10 to 15 um a guess that needs a better source. The sheet's MTF can pin this down; see 6.4.

> Superseded: development time, temperature, developer and agitation are simulated crystal by crystal. See `core/src/chemistry.rs`.

**Push and pull.** Use measured curves when a sheet has them. Otherwise approximate: multiply the slope around `h_mid` by 1.15 per stop pushed (darktable's manual uses "about 15%"), and lower the exposure by one stop. Mark it as approximate in the UI.

### 4.5 Grain

> Superseded. The engine uses coupler exhaustion, fog and crystal sizes read from the published curves. The formula is `noise()` in `filmprof/crystals.py`; the README says how it was tested. Print Grain Index can be converted after all: graininess = 80 log10(rms) + constant (US 5,629,769).

Grain is randomness in how many crystals develop in each small area, so add it to `p_i`, before the film is printed. Paper contrast then amplifies it, as in reality.

Each layer is 1 to 3 sublayers (fast/coarse to slow/fine), the same ones used to fit the curve (6.3). Split `p_i` between sublayers `k` in proportion to their curve at `h'_i`. For a sublayer with maximum `A_k`, developed share `f = p_k / A_k`, and `N_k = ρ_k * px_um²` particles per pixel:

```
variance = A_k² * f * (1 - u*f) / N_k
p_k     += sqrt(variance) * ξ        ξ = standard normal noise
```

- `u` is uniformity: 0 is fully random placement, 1 is evenly spread. Start at 0.9.
- Grain falls with the square root of pixel area, so previews, crops and film formats all come out right without extra logic.
- If `N_k < 20`, draw real binomial or Poisson counts instead of the normal approximation.
- `ξ` comes from a hash of (film-plane pixel x, y, layer, sublayer, seed), so grain does not shimmer when panning and exports are repeatable.
- Then blur the noise by the dye cloud size if it exceeds 0.3 px. Start at σ of 1.5 um.
- For colour film, layers have independent noise. B&W has one.

**Getting `ρ_k` from data.** Sheets quote rms granularity as σ_D through a 48 um round aperture (area 1810 um²). Solve `ρ` so the variance formula, with 1810 in place of `px_um²`, gives that σ_D. Example, Vision3 250D **[eye]**: green about 0.006 in midtones with a 0.011 peak, red about 0.005, blue about 0.013. If a film has no figure, use σ_D ≈ 0.006 * sqrt(ISO / 250) **[start]**.

Kodak's "Print Grain Index" uses a different scale that cannot be converted to rms granularity **[sheet]**. Use it only to rank films.

### 4.6 The finished film

```
D_film(λ) = Dmin(λ) + Σ_i a_i * d_i(λ)
T_film(λ) = 10^(-D_film(λ))
```

- `Dmin(λ)` is the clear base plus fog. For colour negatives it includes the orange mask.
- `d_i(λ)` are *net* dye spectra: dye added minus mask used up. Small negative values are correct; Kodak's own Vision3 curves show one for magenta near 440 nm. Do not clamp them.
- B&W: one "dye" that is a nearly flat neutral.

### 4.7 Printing a negative

The print material is another profile, run through 4.2, 4.4 and 4.6 with `M = 0`, no halation and no grain.

```
L_enl(λ) = Planck(3200 K) * 10^( -(Y*w_Y(λ) + M*w_M(λ)) / 100 )
Ep_j     = t * ∫ L_enl(λ) T_film(λ) Sp_j(λ) dλ
hp_j     = log10(Ep_j) + o_j
```

`o_j` links the sheet's two graphs. Sensitivity is defined as 1 / (exposure that gives a stated density), so `o_j` is the log exposure at which layer `j`'s curve reaches that density. If the sheet does not state the density, as with Endura, assume 1.0.

`Y` and `M` are filter settings in Kodak CC units, where 100 CC is a density of 1.0. `w_Y` covers roughly 400 to 500 nm and `w_M` 500 to 600 nm, with soft edges about 10 nm wide.

**Automatic balance.** Solve the three unknowns `t, Y, M` so that mid grey prints as a neutral of L* = 50, or of visual density 1.0 on cinema print film (`grey_card`, Kodak H-61B) (Newton's method, start from 55Y + 65M). That start point is Kodak's recommended first filter pack for Endura paper **[sheet]**, so a solution far from it suggests bad data. Errors in `o_j` are absorbed by the solve and only shift the filter numbers, so allow slightly negative filter values with a warning. User controls are then offsets from neutral: print brightness, yellow/blue, magenta/green.

**Auto print exposure**, on by default: re-solve `t` when film exposure changes. Overexposing Portra by 2 stops should then show the film's change in character, not just a brighter picture. That is what a lab does.

Single-layer B&W paper: solve only `t`. Paper grade is a choice of curve.

**Lab scanner output** (Frontier, Noritsu type) is just another print profile, with curves and a colour response fitted from real lab scans (7.5). No extra code.

### 4.8 Viewing and output

```
print:  R(λ) = 10^(-D_print(λ)),   slide: T(λ) = 10^(-D_film(λ))
XYZ = ∫ R(λ) * D50(λ) * cmf(λ) dλ   /   ∫ D50(λ) * ybar(λ) dλ
```

Divide by the material's own white (clear base), so paper white becomes screen white. Keep the black level as it is: film blacks are not pure black. Optional viewing glare: add 0 to 2% of white, default 0.5% for paper.

Bradford-adapt D50 to D65, convert to linear sRGB or Display P3, reduce chroma in Oklab for out-of-range colours while keeping lightness, then encode. Export 8-bit JPEG or 16-bit TIFF, with the ICC profile embedded.

## 5. Film profile format

One JSON file per material in `profiles/film/` or `profiles/print/`. The app lists whatever it finds there. The same struct covers film, paper, print film and scanner. Comments below are explanation only; real files are plain JSON, and the numbers shown are placeholders.

```jsonc
{
  "schema": 1,
  "id": "maker_film_name",              // unique, also the file name
  "name": "Display name",
  "maker": "…", "kind": "film",         // film | print
  "process": "C-41",                    // label and UI filter only, never used in maths
  "polarity": "negative",               // negative | reversal
  "view": "transmission",               // transmission | reflection
  "iso": 400, "h_mid": null,            // null = use 10/ISO
  "balance_illuminant": "D55",          // D55 | 3200K | …
  "default_print": "some_print_id",     // null = view directly

  "layers": [                           // 1 or 3 entries; order is top to bottom in the film
    {
      "name": "yellow-forming",
      "log_sensitivity": [ /* 81 values, 380-780 nm */ ],
      "dye": [ /* 81 values, peak about 1, may go slightly negative */ ],
      "scatter": { "amount": 1.0, "sigma_um": 3.5 },
      "halation": 0.001
    }
  ],
  "dmin": [ /* 81 values */ ],
  "base": { "thickness_um": 100, "index": 1.65 },

  "developments": [                     // first entry is normal processing
    {
      "name": "normal",
      "layers": [                       // curve = sum of 1-3 normal CDFs
        { "sublayers": [ { "amount": 0.9, "center": -2.0, "width": 0.31, "grains_per_um2": 0.8, "diameter_um": 1.2 } ], "fog": 0.03, "exhaustion": 2.4 }
      ]
    }
  ],
  "coupling": { "matrix": [[0.15,0.15,0.15],[0.15,0.15,0.15],[0.15,0.15,0.15]], "sigma_um": 12, "spread": 0.3 },
  "grain": { "cloud_um": 1.5 },

  "quality": "sheet",                   // sheet | scans | measured   (shown in the UI)
  "sources": { "curves": "E-4050 p4, digitised", "dye": "estimated from 5207" }
}
```

Curve per layer: `P(h) = Σ_k amount_k * Φ((h - center_k) / width_k)`, with `Φ` the normal CDF. For reversal films this is development, not dye.

Validate on load: array lengths, finite values, increasing `h'`, positive widths, matrix size matching layers. A bad file is listed with its error and skipped. It must never crash the app.

## 6. Building a profile from a data sheet

An offline command-line tool, `filmprof`, not part of the app. Input: a folder per film with digitised CSVs and a short settings file. Output: the JSON above.

### 6.1 Digitise

Many sheets are vector PDFs, so curve points can be extracted exactly from the page's drawing paths (for example with Python `pdfplumber`). For scanned sheets use WebPlotDigitizer. Aim for ±0.02 density and ±2 nm. Save the raw points: they are the source, the JSON is generated.

### 6.2 Turn published densities into dye amounts

Published curves are densitometer readings, and each reading includes all three dyes. Unmix them. For each `h` on the neutral curves, solve for `a = (a1,a2,a3)`:

```
Status_j(a) = -log10( ∫ 10^-(Dmin + Σ a_i d_i) * Π_j(λ) dλ / ∫ Π_j(λ) dλ ) = D_j published
```

Three equations, three unknowns, Newton's method. `Π` is ISO 5-3 **Status M** for negatives and **Status A** for slides and paper. The sheet says which.

Expect some sheets to be inconsistent. The spektrafilm author reports that Kodak data mostly behaves, while Fujifilm data often needs correction. Remedy: assume a grey scale should print neutral through the whole exposure range, and adjust the curves by the smallest smooth amount that achieves it. Record that in `sources`.

### 6.3 Fit the curves

Fit 2 or 3 normal CDFs per layer (1 or 2 for B&W and paper). Where a sheet stops before the shoulder, as Portra 400's does, constrain the fit so the maximum is at least 0.3 above the last point. Mark the shoulder as extrapolated.

### 6.4 Get layer interaction from the MTF curve

Useful because few sheets say anything about DIR couplers. MTF above 100% at 5 to 20 cycles/mm is caused by inhibitor diffusion. Portra 400's peaks at about 108 to 113% in green and blue **[eye]**. For neutral detail at frequency `f`, with neutral slope `γ`, `m = Σ_j M_ij` and equal slopes assumed:

```
MTF(f)  = scatterMTF(f) * (1 - m * γ * Kdir(f)) / (1 - m * γ)
Kdir(f) = exp(-2π² σ_dir² f²)
```

This matches the one-pass method in 4.4. If a second pass is adopted, measure the MTF of the engine itself and fit to that.

Fit `m`, `σ_dir` and the scatter σ to the published MTF together. This fixes each **row sum** of `M`. The split between same-layer and cross-layer needs colour data (7.4). Until then use equal thirds.

With the section 4.4 starting values and 4 um of scatter, this gives about 106% at 25 cycles/mm, so the defaults are in the right region.

### 6.5 What to do when data is missing

| Missing | Use |
|---|---|
| Separate dye spectra (common for stills film; Portra 400's sheet gives only D-min and a mid-grey total) | Dye shapes from a related film that does publish them (Vision3 for Kodak). Then shift and stretch each, up to ±10 nm, so `Dmin + Σ a_i d_i` matches the published mid-grey total |
| Dye data past 700 nm | Extend with the related film's shape. Needed, because paper sees to about 740 nm |
| Granularity | ISO rule in 4.5 |
| MTF | σ_scatter 4 um, `M` defaults |
| Halation strength | Defaults in 4.3 by film class |
| Base | 0.125 mm acetate for 35mm, unless the sheet says otherwise |
| Spectral sensitivity | Do not guess. Mark the film unsupported |

Set `quality` honestly, and show it in the film list.

### 6.6 First films

Prove the engine on four very different films before expanding:

1. **Portra 400**: C-41, orange mask, starter data in Appendix A.
2. **Vision3 250D or 500T**: full sheet including separate dyes and granularity. 500T also tests tungsten balance.
3. **Ektachrome E100**: reversal, no print step.
4. **Tri-X 400**: single layer.

If these four work with no film-specific code, the rest is data entry. Then add in batches: Portra 160/800, Ektar 100, Gold 200, UltraMax 400, ColorPlus 200, Vision3 50D/200T, Provia 100F, Velvia 50/100, Superia 400, Fuji C200, Pro 400H, HP5, FP4, Delta 100/400/3200, T-Max 100/400/3200, Double-X, XP2. Check that each one's sheet actually contains the needed curves. Data sheet archives: `125px.com/docs` and `juneleung.github.io/filmdoc`.

Print materials needed: one RA-4 paper (Endura), Kodak 2383 print film, one B&W paper, and later a lab-scanner profile.

## 7. Calibration with real film

Data sheets alone give the right character with visibly imperfect colour. This section closes the gap. Camera and scanner calibration are done **once**. Each extra film then costs one roll.

### 7.1 Rules

- Fit **film** against scans of the **negative itself**, not finished lab pictures. Finished scans mix the film with the scanner's inversion and corrections.
- Change one thing at a time, in the order of 7.4.
- Same light, lens, lab and scanner for all films.
- The correction recipe applied to calibration photos must be the one the app applies to user photos (4.1). Only technical corrections: evenness, exposure, camera colour. No contrast, saturation, highlight or auto white balance edits.

### 7.2 Camera profile (once per digital camera)

1. Photograph a ColorChecker in even daylight, RAW, with no patch clipped. Then photograph a plain grey card in the same place.
2. Divide the chart photo by the blurred grey card photo. This evens out lighting and vignetting.
3. Apply the fixed D55 white balance.
4. Fit a 3x3 matrix from camera RGB to the chart's known XYZ under D55, minimising ΔE00, with white held exactly neutral. Use a plain matrix: it stays linear with exposure, and lookup-table profiles often do not.

Without a chart, use the camera matrix that ships with the RAW decoder. Any camera then works, slightly less accurately.

### 7.3 Scanner linearisation (once per scanner)

1. Scan with every automatic feature off: no inversion, sharpening, dust removal, or colour or exposure correction. 16-bit linear. Lock exposure for all frames. A digital camera over a high-CRI light panel also works.
2. Scan a calibrated transmission step wedge (a 21-step type with 0.15 density steps is common). Fit scanner value to density per channel.
3. Include one unexposed developed frame per film. That is `Dmin`.

### 7.4 One roll per film

Meter carefully, then change exposure with **shutter speed only**. Take matching RAW photos on the digital camera from the same position.

| Frames | Subject | Exposures | Gives |
|---|---|---|---|
| 1 | Lens cap on | - | Dmin |
| 9 | ColorChecker plus grey scale, daylight | -3 to +5 stops, 1-stop steps | Curves, interaction, dyes |
| 5 | Same, tungsten light | -1 to +3 | Sensitivity shapes |
| 4 | Grey card, out of focus, evenly lit | -2, 0, +2, +4 | Grain |
| 3 | Small bright lamp against black | 0, +2, +4 | Halation |
| 2 | Slanted black/white edge, sharp lens, tripod | 0, +1 | Sharpness, inhibitor spread |
| 3 | Vivid fabrics, flowers, LED light | 0 | Known weak spots |
| 6 | Real scenes with skin, foliage, sky | 0 and +1 | **Validation only, never used for fitting** |

That is 33 frames, leaving 3 spare. For slide film use half-stop steps from -2 to +2 instead. For B&W, the chart still matters: it shows how colours become greys.

**Fit in this order**, each step starting from the data-sheet profile:

1. `Dmin` from the blank frame.
2. Curve centres and widths, from the grey patches. Treat each frame's true exposure as unknown within ±0.15 stop, because film-camera shutters are inaccurate.
3. Interaction matrix `M`, plus small shifts of dyes (±10 nm) and sensitivities (±5 nm), from the colour patches. Keep row sums near the MTF result.
4. Scatter and inhibitor spread, from the slanted edge.
5. Halation strength and base thickness, from the lamp frames.
6. Grain density and uniformity, from the grey frames: match both the variance at each density and the noise spectrum, after accounting for scanner blur.

In steps 2 and 3, feed the model the chart's **known reflectance spectra**, not colours upsampled from RGB. Otherwise the fit bends the film to compensate for upsampling error. Afterwards, run the full path from the digital RAW and report that error separately.

Minimise `Σ (simulated density - scanned density)² + λ Σ ((parameter - sheet value) / allowed range)²`. The second part stops the fit inventing nonsense. Levenberg-Marquardt or any bounded least-squares solver will do. Simulated density must use the scanner's channel responses. If unknown, fit one 3x3 density matrix per scanner, shared by all films, never one per film.

### 7.5 Matching a lab's look

Have the same roll scanned normally by the lab. Keep the film profile fixed, and fit only a print-type profile (curves plus dyes) so the simulated negative lands on the lab's files. Labs adjust each frame, so solve a brightness and colour offset per frame.

### 7.6 Using internet material

| Material | Use for |
|---|---|
| Data sheets | Starting profile: curves, sensitivity, dyes, MTF |
| Unedited negative scans that include a colour chart | Colour fitting, at low weight |
| Full-resolution lab scans | Judging grain and halation, at low weight |
| Edited or resized pictures | Visual reference only. Never fit to them: lab, exposure and edits are unknown |

Respect copyright: do not bundle other people's images with the app.

### 7.7 Accuracy goals

Goals, not promises:

| Stage | Chart patches, held-out frames | Grey scale |
|---|---|---|
| Data sheet only | mean ΔE00 under 8 | under 4 |
| One calibrated roll | mean under 2.5, 95th percentile under 6 | under 1.5 |

Final check: a blind side-by-side of the 6 validation scenes, real against simulated.

## 8. Engine design

### Bake, then render

All spectral maths collapses into small tables that are rebuilt when a film, paper or filter setting changes. Per-pixel work is then only lookups, curves, blurs and noise. This is what makes many films cheap: every film has the same per-pixel cost.

| Table | From | To | Size | Rebuild when |
|---|---|---|---|---|
| A | scene colour, brightness removed | layer exposures | 3 x 64 x 64 | film, scene light or camera filter changes |
| Curves | `h` | `P`, `g` | 1D, 1024 | film or development changes |
| B | film dye amounts | log paper exposures | 33³ | film, paper, lamp or Y/M filter changes |
| Curves | `hp` | paper dye amounts | 1D, 1024 | paper changes |
| C | paper dye amounts | output linear RGB | 33³ | paper or output space changes |

- Store B in log exposure, and C as a cube root, so interpolation stays accurate. Use tetrahedral interpolation.
- Slides skip B: C maps film dyes straight to output. B&W uses 1D versions.
- `t` (print brightness) is only an added offset to `hp`, so it needs no rebuild.
- Keep a slow direct-spectral function and test the tables against it.

### Render order and caching

1. Decode, camera colour → cache
2. Table A, scatter, halation → cache layer exposures
3. Log, exposure, interaction, grain → cache film dye amounts
4. Table B, paper curve, table C, encode

Re-run only from the first stage a slider affects. Print sliders touch stage 4 only.

### Project layout

```
Cargo.toml            workspace
core/                 engine library: profiles, spectra, tables, render. No UI dependency.
app/                  GPUI front end
filmprof/             profile builder and calibration fitting (command line)
profiles/film, profiles/print
sources/<film id>/    digitised CSVs and notes
data/                 CIE tables, illuminants, Status A/M, chart spectra
```

Crates: `rayon` (parallel rows), `serde` + `serde_json`, `image` (JPEG/PNG/TIFF), `rawler` (RAW). Write the blurs, interpolation and noise by hand; each is short. Large blurs (σ over 4 px, mainly halation) run on a downscaled copy.

`rawler` 0.8.0 (2026-08-30, LGPL-2.1) has a develop pipeline with separate steps: Rescale, Demosaic, FujiRotate, CropActiveArea, WhiteBalance, Calibrate, CropDefault, SRgb. Stop before WhiteBalance and do the colour steps here, because 4.1 needs fixed D55. Its docs do not name the demosaic algorithm, so check the quality on fine detail. LGPL has conditions if the app is ever distributed closed-source.

### Speed targets

- Preview about 1600 px wide: print sliders under 100 ms, film sliders under 300 ms.
- Export 24 MP: under 10 s.
- If the CPU version misses these after profiling, port stages 2 to 4 to `wgpu` compute shaders in `core`, keeping the CPU version as the test reference.

### Tests that must exist

1. **Neutral invariant**: a uniform grey through 4.3 and 4.4 equals the published curve within 0.002 density, at 9 exposures, for every profile.
2. **Energy**: every blur keeps the mean of a random image within 0.1%.
3. **Linearity**: doubling scene light equals +1 EV exactly.
4. **Tables against direct spectral**: maximum ΔE00 below 0.5 over 1000 random colours.
5. **Grain scaling**: measured σ_D over a 48 um aperture matches the profile within 5%, and halves when pixel pitch doubles.
6. **Grey prints neutral**: mid grey lands at L* 50 ± 0.5, chroma below 0.5.
7. **Interaction**: with `M` set to 0, red patch saturation drops; with defaults it rises; greys do not move.
8. **Reversal**: more exposure gives a lighter slide.
9. **Loader**: each kind of broken profile gives an error, not a crash.
10. **All profiles** in the folder load and render a small test image.

## 9. Front end: GPUI

**Verdict: workable, with one real limit.** GPUI can display the result, but on Windows it has no documented way to show a texture made by your own GPU code. The `surface()` element is macOS/iOS only in version 0.3.0. So finished pixels go through normal memory as an image. For a preview of about 2 megapixels that is fine. The engine stays in `core` with no GPUI dependency, so the UI could be replaced later. If direct GPU display becomes essential, `egui` with `wgpu` is the simpler fallback.

Facts checked on 2026-12-16:

| Item | Finding |
|---|---|
| `gpui` | 0.3.0 (2026-12-09), Apache-2.0. Pre-1.0, breaking changes expected |
| `gpui-component` | 1.0.0 (2026-12-14), Apache-2.0, requires exactly `gpui =0.3.0`. Has `slider`, `select`, `switch`, `tab`, `resizable` and `chart` modules |
| Windows | Runs natively. DirectX 11 is among the listed backends |
| Showing pixels | `RenderImage::new(frames)` using `image` crate frames, documented as **BGRA**. Then `img(Arc<RenderImage>)` or `Window::paint_image` |
| Freeing pixels | `Window::drop_image` / `App::drop_image`. Call it on every replaced preview, or GPU memory grows |
| Files | `App::prompt_for_paths`, `App::prompt_for_new_path`. For drag-and-drop try `on_drop::<ExternalPaths>`; confirm it fires for files |
| Background work | `cx.background_spawn`, `cx.spawn` |
| Not documented | Colour management, HDR, bit depth above 8, whether alpha is premultiplied |

Pin exact versions of both crates and commit `Cargo.lock`.

First UI task, before anything else: show a generated pure-red image and confirm it is red, not blue. Keep alpha at 255 so premultiplication does not matter.

**Colour on screen.** Assume nothing is colour-managed. Version 1 shows sRGB, which looks oversaturated on a wide-gamut monitor. Later, read the monitor's ICC profile from Windows and convert the preview. Exports are unaffected.

**Layout**

- **Left**: film list. Search, filter by type (colour negative, slide, cinema, B&W), maker and ISO. Show the `quality` label. Favourites on top.
- **Centre**: image. Fit, 100%, pan, and hold-to-compare with the original. At 100%, render only the visible crop plus a margin of three times the largest blur, so grain is real.
- **Right**: controls, in physical order.
  - *Camera*: exposure (EV), film format, camera filter.
  - *Film*: development (normal, push, pull), grain, halation, colour interaction. Each is a multiplier where 1.0 is the real film.
  - *Print*: paper or scanner choice, brightness, yellow/blue, magenta/green, auto exposure.
- **Bottom**: file name, film, export button.

Hide controls that do not apply, such as print controls for slides and colour filtration for B&W. This comes from profile data (`polarity`, layer count, `default_print`), not film names.

**Responsiveness.** Never render on the UI thread. Give each request a rising number; a worker drops its result if a newer number exists. While dragging, render at half size, then at full preview size on release. Failures show as a message and the last good image stays.

Save settings as JSON beside the photo or in app data. Never modify the original file.

## 10. Build order

| Step | Done when |
|---|---|
| 1. `core`: spectra, tables, one colour negative with paper, small command-line test program | A RAW becomes a believable picture; tests 1, 3, 4 and 6 pass |
| 2. `filmprof`: digitised CSV to JSON | Portra 400 rebuilt from digitised curves, not Appendix A |
| 3. Interaction, scatter, halation, grain | Tests 2, 5 and 7 pass |
| 4. Slide, B&W, cinema | All four films in 6.6 work with no film-specific code; tests 8 to 10 pass |
| 5. GPUI app | Open, choose film, adjust, export |
| 6. Film library | Batches from 6.6, each with sources recorded |
| 7. Calibration fitting | When the user has shot a roll |

Show the user real output pictures after steps 1, 3 and 4. Numbers alone will not reveal an ugly result.

## 11. Known weak spots

- LEDs, neon, fluorescent colours and some flowers: their true spectrum cannot be recovered from RGB.
- Blown highlights in the source photo stay blown, where film would have kept detail. Advise exposing digital photos for the highlights.
- Dye spectra for stills films are mostly inferred.
- The interaction matrix is the least documented part. Expect the most tuning here.
- Curve shoulders beyond the sheet's range are extrapolated.
- Batch, age, lab and scanner vary in reality, sometimes by more than this model's error.

## 12. Licences

- **spektrafilm** (Andrea Volpato) is an existing open project doing much of this. Code is GPL-3.0; film profiles are CC BY-SA 4.0. Reading its documentation and comparing results is fine. Copying code makes this app GPL. Using its profiles requires credit and share-alike on those files, plus a conversion step. It is the best cross-check available: run the same image through both.
- **rgb2spec**: BSD-3-Clause. **gpui**, **gpui-component**: Apache-2.0. **rawler**: LGPL-2.1.
- Film names are trademarks. Fine for personal use; get advice before selling an app that uses them.

Reference data to obtain, checking each licence: CIE 1931 2° observer, D50/D55/D65 spectra, ISO 5-3 Status A and M responses, ColorChecker reflectances. The Python `colour-science` package is a good place to look.

## Appendix A: starter data

**All values below were read by eye from rendered graphs [eye].** Expect ±0.05 density, ±0.1 log sensitivity, ±5 nm. They exist so step 1 can start at once. Replace them in step 2. Interpolate linearly. Outside a listed range, let log sensitivity fall by 0.1 per nm.

### A.1 Portra 400 (Kodak E-4050, January 2025)

Stated in text **[sheet]**: ISO 400, daylight, Process C-41, Status M, base 0.10 mm ESTAR (35mm and 120), no reciprocity correction from 1/10,000 s to 1 s, "Log H Ref -1.44".

Density on a neutral:

| h | R | G | B |
|---|---|---|---|
| -3.45 | 0.22 | 0.65 | 0.87 |
| -3.0 | 0.23 | 0.66 | 0.88 |
| -2.75 | 0.26 | 0.69 | 0.93 |
| -2.5 | 0.35 | 0.80 | 1.09 |
| -2.0 | 0.60 | 1.06 | 1.41 |
| -1.5 | 0.88 | 1.34 | 1.73 |
| -1.0 | 1.16 | 1.61 | 2.05 |
| -0.5 | 1.43 | 1.89 | 2.37 |
| 0.0 | 1.71 | 2.16 | 2.70 |
| 0.55 | 2.02 | 2.46 | 3.05 |

Log sensitivity, as nm:value

- Yellow-forming (blue): 380:1.70, 390:2.25, 400:2.58, 430:2.57, 450:2.55, 470:2.60, 478:2.50, 490:2.00, 503:1.20, 520:0.28
- Magenta-forming (green): 390:1.25, 400:1.55, 420:1.48, 440:1.33, 470:1.38, 480:1.65, 500:2.03, 520:2.20, 540:2.45, 550:2.53, 560:2.48, 575:2.30, 585:1.90, 600:0.68
- Cyan-forming (red): 490:0.38, 510:0.65, 530:0.80, 545:0.77, 555:0.82, 565:1.10, 575:1.40, 585:1.90, 600:2.15, 620:2.40, 640:2.42, 650:2.62, 660:2.50, 670:1.60, 680:0.70

Minimum density: 400:0.69, 410:0.67, 420:0.76, 440:0.82, 470:0.78, 490:0.75, 510:0.79, 520:0.74, 530:0.66, 550:0.60, 570:0.54, 590:0.32, 600:0.25, 610:0.21, 630:0.19, 680:0.21, 700:0.22

Mid-grey total, including minimum density: 400:1.33, 420:1.63, 440:1.88, 450:1.89, 460:1.86, 480:1.68, 490:1.60, 500:1.60, 510:1.65, 530:1.62, 545:1.61, 555:1.52, 570:1.20, 580:0.98, 590:0.80, 600:0.75, 610:0.76, 630:0.86, 650:1.02, 670:1.16, 690:1.26, 700:1.27

MTF: about 103 to 105% at 2.5 cycles/mm; blue peaks near 113% and green near 108% around 12; at about 80 cycles/mm blue 46%, green 38%, red 20%. Red falls to 50% at roughly 40.

The sheet has no separate dye curves and no rms granularity. Use A.2 for dyes.

### A.2 Kodak negative dye shapes (Vision3 250D, H-1-5207, March 2022)

Peak-normalised, minimum density subtracted **[sheet]**. Use as the starting dyes for Kodak C-41 films.

- Yellow: 400:0.50, 420:0.80, 445:1.00, 460:0.95, 480:0.65, 500:0.38, 520:0.17, 540:0.08, 560:0.04, 600:0.01, 780:0
- Magenta: 400:0.00, 430:0.00, 440:-0.02, 460:0.03, 480:0.20, 500:0.50, 520:0.85, 537:1.00, 550:0.93, 570:0.60, 590:0.30, 610:0.16, 650:0.08, 700:0.06, 780:0.02
- Cyan: 400:0.22, 430:0.10, 460:0.04, 500:0.03, 540:0.06, 570:0.17, 600:0.42, 640:0.80, 670:0.98, 685:1.00, 700:0.97, 730:0.78, 760:0.45, 780:0.27

### A.3 Portra Endura paper (Kodak E-4021, October 2003)

Process RA-4, Status A, reflection. First filter pack 65M + 55Y **[sheet]**.

Density, all three layers close together: -1.93:0.09, -1.7:0.11, -1.5:0.22, -1.4:0.36, -1.3:0.55, -1.2:0.82, -1.1:1.15, -1.0:1.46, -0.9:1.80, -0.8:2.05, -0.7:2.22, -0.5:2.42, -0.3:2.52, -0.08:2.60. Blue levels off lower, at about 2.49. Green is slightly slower between -0.9 and -0.5.

Log sensitivity

- Yellow-forming: 380:-0.05, 400:0.60, 410:0.72, 420:0.70, 440:1.00, 450:1.15, 460:1.45, 473:1.73, 480:1.50, 490:0.50, 500:-0.90, 510:-1.50
- Magenta-forming: 390:0.00, 395:-0.45, 410:-0.50, 420:-0.72, 440:-0.50, 460:-0.15, 480:0.15, 500:0.50, 520:0.48, 535:0.70, 550:1.13, 560:0.30, 570:-0.80, 585:-1.75
- Cyan-forming: 495:-1.40, 510:-1.25, 530:-1.20, 545:-1.05, 565:-1.45, 590:-1.35, 620:-1.20, 640:-0.95, 660:-0.92, 680:-0.60, 700:-0.15, 715:-0.60, 740:-1.60

Dyes

- Yellow: 380:1.30, 400:1.05, 420:0.93, 450:0.99, 480:0.75, 500:0.53, 520:0.33, 540:0.20, 560:0.14, 600:0.10, 700:0.06
- Magenta: 380:1.38, 400:0.80, 430:0.18, 445:0.18, 470:0.30, 500:0.58, 520:0.80, 548:1.00, 570:0.85, 590:0.52, 610:0.32, 640:0.22, 700:0.15
- Cyan: 380:1.43, 410:0.40, 430:0.22, 470:0.14, 500:0.17, 530:0.27, 560:0.46, 590:0.72, 610:0.90, 633:1.00, 660:0.87, 680:0.68, 700:0.51

The sheet has no paper-white spectrum. Start with a flat 0.09.

## Appendix B: sources

- Kodak Portra 400, E-4050: https://www.freestylephoto.com/static/pdf/product_pdf/kodak/e4050_Kodak_Portra_400.pdf
- Kodak Portra/Supra Endura paper, E-4021: https://125px.com/docs/unsorted/kodak/e4021.pdf
- Kodak Vision3 250D, H-1-5207: https://www.kodak.com/content/products-brochures/Film/VISION3-250D-Technical-Data-EN.pdf
- Jakob and Hanika 2019, RGB to spectrum: https://rgl.epfl.ch/publications/Jakob2019Spectral and https://github.com/mitsuba-renderer/rgb2spec
- Newson, Delon and Galerne 2017, a more physical grain model, if 4.5 proves too simple: https://www.ipol.im/pub/art/2017/192/article.pdf
- spektrafilm: https://github.com/andreavolpato/spektrafilm
- Its author's write-up: https://discuss.pixls.us/t/spectral-film-simulations-from-scratch/48209
- darktable's spektrafilm module, useful for control names and behaviour: https://docs.darktable.org/usermanual/5.8/en/module-reference/processing-modules/spektrafilm/
- vkdt's film module: https://jo.dreggn.org/vkdt/src/pipe/modules/filmsim/readme.html
- GPUI: https://docs.rs/gpui/0.3.0/gpui/ and https://docs.rs/gpui-component/1.0.0/gpui_component/
- rawler: https://docs.rs/rawler/0.8.0/rawler/

Not verified: the unit of λ in `rgb2spec`'s evaluation code (nm inferred), whether `on_drop::<ExternalPaths>` is the right hook for files, and which other films' sheets contain every curve needed. The halation and interaction formulas in 4.3, 4.4 and 6.4 are this spec's own simplified models, not published ones.
