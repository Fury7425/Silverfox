"""Convert the spektrafilm profiles (Andrea Volpato, CC BY-SA 4.0) in sources/spektrafilm to Silverfox profiles."""
import json
import numpy as np
from common import ROOT, WL, curve, grains, sublayers, arr, save

SRC = ROOT/"sources/spektrafilm"
CREDIT = ("Derived from spektrafilm by Andrea Volpato, https://github.com/andreavolpato/spektrafilm, licensed CC BY-SA 4.0. "
          "Modified for Silverfox: converted format, extended dyes, added grain, scatter, halation and interaction values.")
# id: (name, maker, process, iso)
FILM = {
 "fujifilm_c200": ("Fujicolor C200", "Fujifilm", "C-41", 200), "fujifilm_pro_400h": ("Pro 400H", "Fujifilm", "C-41", 400),
 "fujifilm_xtra_400": ("Superia X-TRA 400", "Fujifilm", "C-41", 400), "fujifilm_provia_100f": ("Provia 100F", "Fujifilm", "E-6", 100),
 "fujifilm_velvia_100": ("Velvia 100", "Fujifilm", "E-6", 100), "kodak_ektachrome_100": ("Ektachrome E100", "Kodak", "E-6", 100),
 "kodak_kodachrome_64": ("Kodachrome 64", "Kodak", "K-14", 64), "kodak_ektar_100": ("Ektar 100", "Kodak", "C-41", 100),
 "kodak_gold_200": ("Gold 200", "Kodak", "C-41", 200), "kodak_ultramax_400": ("UltraMax 400", "Kodak", "C-41", 400),
 "kodak_portra_160": ("Portra 160", "Kodak", "C-41", 160), "kodak_portra_400": ("Portra 400", "Kodak", "C-41", 400),
 "kodak_portra_800": ("Portra 800", "Kodak", "C-41", 800), "kodak_verita_200d": ("Verita 200D", "Kodak", "ECN-2", 200),
 "kodak_vision3_50d": ("Vision3 50D", "Kodak", "ECN-2", 50), "kodak_vision3_250d": ("Vision3 250D", "Kodak", "ECN-2", 250),
 "kodak_vision3_200t": ("Vision3 200T", "Kodak", "ECN-2", 200), "kodak_vision3_500t": ("Vision3 500T", "Kodak", "ECN-2", 500)}
PRINT = {
 "kodak_portra_endura": ("Portra Endura", "Kodak", "RA-4"), "kodak_supra_endura": ("Supra Endura", "Kodak", "RA-4"),
 "kodak_ultra_endura": ("Ultra Endura", "Kodak", "RA-4"), "kodak_endura_premier": ("Endura Premier", "Kodak", "RA-4"),
 "kodak_ektacolor_edge": ("Ektacolor Edge", "Kodak", "RA-4"), "fujifilm_crystal_archive_typeii": ("Crystal Archive Type II", "Fujifilm", "RA-4"),
 "kodak_2383": ("Vision 2383 print film", "Kodak", "ECP-2"), "kodak_2393": ("Vision Premier 2393 print film", "Kodak", "ECP-2")}
PUSH = {"kodak_portra_800": [("Push +1", "kodak_portra_800_push1", 1600), ("Push +2", "kodak_portra_800_push2", 3200)]}
# Order inside the film is top to bottom: blue-, green-, red-sensitive. The source lists red, green, blue.
ORDER, NAMES = (2, 1, 0), ("blue-sensitive", "green-sensitive", "red-sensitive")
SCATTER = (2.6, 2.9, 5.0)                    # um, from the 80 and 40 c/mm points of Portra 400's MTF, E-4050 [eye]
HALO = (0.001, 0.003, 0.03)                  # [start] spec 4.3
GRAIN = (0.013, 0.006, 0.005)                # rms at mid grey for ISO 250 [eye, H-1-5207]

load = lambda s: json.loads((SRC/f"{s}.json").read_text("utf-8"))
A = lambda x: np.array(x, float)
V3 = load("kodak_vision3_250d")["data"]

def extend(y, ref=None):
    """Fill missing ends: scaled reference shape if given, otherwise hold the end value."""
    y = A(y).copy(); ok = np.where(np.isfinite(y))[0]; a, b = ok[0], ok[-1]
    y[:a], y[b+1:] = y[a], y[b]
    if ref is not None:
        r = extend(ref)
        for e, s in ((a, slice(0, a)), (b, slice(b+1, None))):
            if abs(r[e]) > 0.02: y[s] = r[s]*np.clip(y[e]/r[e], 0, 3)
    return y

def subs(stock):
    """Sum-of-CDF curves. Reversal curves fall with exposure; their mirror image is development (spec 4.4)."""
    d = load(stock)["data"]; m = d["density_curves_model"]; out = []
    for i in ORDER:
        s = sorted(zip(A(m["amplitudes"])[i], A(m["centers"])[i], A(m["sigmas"])[i]), key=lambda t: t[1])
        s = [tuple(map(float, t)) for t in s]; p = curve(A(d["log_exposure"]), s); ref = A(d["density_curves"])[:, i]
        if load(stock)["info"]["type"] == "positive":
            p = sum(t[0] for t in s)-p
        assert np.abs(p-ref).max() < 0.01, (stock, i, np.abs(p-ref).max())
        out.append(s)
    return out

def build(stock, kind):
    src = load(stock); info, d = src["info"], src["data"]
    neg_film = kind == "film" and info["type"] == "negative"
    name, maker, process, *iso = (FILM if kind == "film" else PRINT)[stock]
    iso = iso[0] if iso else None
    cd, ls = A(d["channel_density"]), A(d["log_sensitivity"])
    halo = np.array(HALO)*(5 if info["antihalation"] == "weak" else 1)*(0.3 if process == "ECN-2" else 1)
    layers = []
    for n, i in enumerate(ORDER):
        l = {"name": NAMES[n], "log_sensitivity": arr(np.maximum(extend(ls[:, i]), -9), 3),
             "dye": arr(extend(cd[:, i], A(V3["channel_density"])[:, i] if neg_film else None))}
        if kind == "film": l |= {"scatter": {"amount": 1.0, "sigma_um": SCATTER[n]}, "halation": round(float(halo[n]), 5)}
        layers.append(l)
    def dev(name, s, ei=None):
        ls = []
        for n, sub in enumerate(subs(s)):
            rho = None
            if kind == "film":
                rho = grains(sub, GRAIN[n]*(iso/250)**0.5, float(curve(0.0, sub)))
            ls.append(sublayers(sub, rho))
        return {"name": name, **({"ei": ei} if ei else {}), "layers": ls}
    # Interaction: spec 4.4's 0.15 belongs to a neutral slope of 0.58. Keep strength * slope constant, so steep slide films stay stable.
    hh = np.linspace(-2.5, 2.5, 501); slope = np.mean([np.gradient(curve(hh, q), hh).max() for q in subs(stock)])
    inter = round(min(0.15, 0.15*0.62/slope), 4) if kind == "film" else 0.0
    p = {"schema": 1, "id": stock, "name": name, "maker": maker, "kind": kind, "process": process,
         "polarity": "reversal" if info["type"] == "positive" else "negative",
         "view": "reflection" if info["support"] == "paper" else "transmission",
         "iso": iso, "h_mid": 1.0,                                  # source curves have mid grey at log exposure 0
         "balance_illuminant": {"D55": "D55", "T": "3200K", "TH-KG3": "3200K"}[info["reference_illuminant"]],
         "default_print": "generic_lab_scan" if process == "C-41" else info["target_print"], "layers": layers,
         "dmin": arr(extend(d["base_density"])),
         "base": {"thickness_um": 100, "index": 1.65} if stock.startswith("kodak_portra") else {"thickness_um": 125, "index": 1.48},
         "developments": [dev("Normal", stock)]+[dev(n, s, ei) for n, s, ei in PUSH.get(stock, [])],
         "coupling": {"matrix": [[inter]*3]*3, "sigma_um": 12},
         "grain": {"uniformity": 0.9, "cloud_um": 1.5}, "quality": "sheet",
         "sources": {"license": CREDIT, "curves": "manufacturer's sheet, via spektrafilm", "dyes": "spektrafilm"+("; beyond the sheet's range, Vision3 250D shape" if neg_film else ""),
                     "interaction, scatter, halation, grain": "starting estimates, not measured"}}
    if kind == "print": del p["default_print"], p["grain"], p["base"], p["iso"]
    save(kind, p); return p

def no_remjet():
    """Vision3 500T sold without its rem-jet backing and processed in C-41 (CineStill 800T type)."""
    p = build("kodak_vision3_500t", "film")
    p |= {"id": "vision3_500t_no_remjet", "name": "500T without rem-jet", "maker": "Kodak-derived", "process": "C-41", "iso": 800,
          "default_print": "generic_lab_scan", "quality": "estimated"}
    for l, q in zip(p["layers"], (0.01, 0.04, 0.25)): l["halation"] = q
    for l in p["developments"][0]["layers"]:
        for s in l["sublayers"]: s["center"], s["width"] = round(s["center"]/1.15, 4), round(s["width"]/1.15, 4)
    p["sources"] |= {"curves": "Vision3 500T with contrast raised 15% as a stand-in for C-41 processing (estimated)", "halation": "estimated: no backing layer"}
    save("film", p)

if __name__ == "__main__":
    for s in FILM: build(s, "film")
    for s in PRINT: build(s, "print")
    no_remjet()
    print(len(FILM)+1, "films,", len(PRINT), "print materials")
