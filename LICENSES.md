# Data and libraries in Silverfox

**Film and print profiles**
- Most colour profiles are derived from [spektrafilm](https://github.com/andreavolpato/spektrafilm) by Andrea Volpato, licensed CC BY-SA 4.0 and modified for Silverfox. See `profiles/SPEKTRAFILM_LICENSE.txt` and `profiles/CHANGELOG.txt`. Those files stay under CC BY-SA 4.0. No spektrafilm code is used.
- Black-and-white profiles were made for Silverfox from points read off Kodak Alaris and Ilford data sheets.
- Density, sensitivity, dye, grain, sharpness and crystal data were read from Kodak and Fujifilm data sheets, Kodak's processing manual (Module 8), CineStill's Cs41 instructions and US patents 6,696,232, 5,629,769, 5,985,529 and 5,318,885. Only the numbers are kept, in `sources/digitised` and `sources/emulsions`.
- Each profile's `sources` entry says where its values come from and which are estimates.

**Colour science tables** (`core/data/spectra.csv`): CIE 1931 2° observer and illuminants D50, D55 and D65 from the [CIE](https://cie.co.at/data-tables) open data. The observer table is CC BY-SA 4.0.

**Method**: the RGB-to-spectrum step follows Jakob and Hanika, *A Low-Dimensional Function Space for Efficient Spectral Upsampling* (2019), with our own solver.

**Libraries**: rawler (LGPL-2.1), image, rayon, rustfft, serde, serde_json (MIT or Apache-2.0). The window: egui, eframe, wgpu, half, rfd (MIT or Apache-2.0, some also Zlib), bytemuck. On Windows the app reads Bahnschrift and Malgun Gothic from the computer. Silverfox does not ship those fonts. rawler's LGPL sets conditions if Silverfox is ever distributed as closed source.

Film names are trademarks of their owners and only say which material a profile imitates.
