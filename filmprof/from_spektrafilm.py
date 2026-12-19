"""Convert the spektrafilm profiles (Andrea Volpato, CC BY-SA 4.0) in sources/spektrafilm to Silverfox profiles."""
import functools, json
import numpy as np
from scipy.optimize import nnls
from scipy.stats import norm
import colour_sheets as sheets, crystals
from common import ROOT, WL, curve, sublayers, arr, save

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

load = lambda s: json.loads((SRC/f"{s}.json").read_text("utf-8"))
A = lambda x: np.array(x, float)
V3 = load("kodak_vision3_250d")["data"]
SHEETS = json.loads((ROOT/"sources/digitised/colour_curves.json").read_text("utf-8")); VISION3 = ("kodak_vision3_50d", "kodak_vision3_200t", "kodak_vision3_500t")

def extend(y, ref=None):
    """Fill missing ends: scaled reference shape if given, otherwise hold the end value."""
    y = A(y).copy(); ok = np.where(np.isfinite(y))[0]; a, b = ok[0], ok[-1]
    y[:a], y[b+1:] = y[a], y[b]
    if ref is not None:
        r = extend(ref)
        for e, s in ((a, slice(0, a)), (b, slice(b+1, None))):
            if abs(r[e]) > 0.02: y[s] = r[s]*np.clip(y[e]/r[e], 0, 3)
    return y

extend2 = lambda q: np.array([extend(v, r) for v, r in zip(q, A(V3["channel_density"])[:, list(ORDER)].T)])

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

def joined(old, nm, new):
    """The sheet's own reading where it has one; outside, the old curve moved to meet it."""
    w = np.isin(WL, nm); y = old.copy(); y[w] = new; a, b = np.flatnonzero(w)[[0, -1]]; y[:a] += new[0]-old[a]; y[b+1:] += new[-1]-old[b]; return y
def sheet_colours(stock, sens, dye):
    """Light sensitivities (log) and dyes, layer by layer, read from the sheet where its charts are vectors."""
    own = SHEETS.get(stock, {}); sens, dye = sens.copy(), dye.copy()
    for i, c in enumerate(("blue", "green", "red")):
        if "sensitivity" in own: q = own["sensitivity"][c]; k = np.isin(WL, q["nm"]); v = A(q["log"]); sens[i] = joined(sens[i], q["nm"], v+(sens[i][k]-v)[v > v.max()-1].mean())
    for i, c in enumerate(("yellow", "magenta", "cyan")):
        if "dyes" in own: dye[i] = joined(dye[i]/dye[i].max(), own["dyes"][c]["nm"], A(own["dyes"][c]["density"])/max(own["dyes"][c]["density"]))
    return sens, dye
@functools.lru_cache(None)
def vision3_dyes():
    """The other Vision3 films' charts are pictures. Their dyes get the mean change that the three printed charts brought: it differs by only 1 % between the three."""
    d = [A(load(f)["data"]["channel_density"])[:, list(ORDER)].T for f in VISION3]; return np.mean([sheet_colours(f, q, extend2(q))[1]-extend2(q)/extend2(q).max(1)[:, None] for f, q in zip(VISION3, d)], 0)
def layer_curves(stock, h, old, dye0, dye, dmin, tone, status):
    """Dye made by each layer so that the film's blue, green and red density follow the sheet's charts (or, without one, stay what they were). Returns them and the error left."""
    net = lambda a, d: sheets.density(a@d+dmin, status)-sheets.density(dmin, status); goal = net(old, dye0); top = np.full(len(h), True)
    if tone:
        x, y = A(tone["logE"]), np.stack([A(tone[c])-tone[c][0] for c in ("blue", "green", "red")], 1); at = lambda t: np.stack([np.interp(x+t, h, g) for g in goal.T], 1)
        t = min(np.arange(-5, 2, .01), key=lambda t: ((at(t)-y)**2).sum()); last = x[-1]+t; end = at(t)[-1]
        goal = np.stack([np.where(h <= last, np.interp(h-t, x, v), g-e+v[-1]) for g, v, e in zip(goal.T, y.T, end)], 1)
    a = old.copy()
    for _ in range(30): a = a-np.linalg.solve(sheets.slopes(a@dye+dmin, dye, status), (net(a, dye)-goal)[..., None])[..., 0]
    return np.maximum(a, 0), goal
def as_sublayers(h, p):
    """Any rising curve as a sum of emulsions. crystals.py replaces them by real crystal sizes."""
    c = np.arange(h[0], h[-1], .12); B = norm.cdf((h[:, None]-c)/.25); q, _ = nnls(np.r_[B, .01*np.eye(len(c))], np.r_[p, np.zeros(len(c))], maxiter=20000); return [(float(a), float(m), .25) for a, m in zip(q, c) if a > 1e-5]

def build(stock, kind):
    src = load(stock); info, d = src["info"], src["data"]
    neg_film = kind == "film" and info["type"] == "negative"
    name, maker, process, *iso = (FILM if kind == "film" else PRINT)[stock]
    iso = iso[0] if iso else None
    cd, ls = A(d["channel_density"]), A(d["log_sensitivity"]); slide, dmin = info["type"] == "positive", extend(d["base_density"])
    sens = np.array([np.maximum(extend(ls[:, i]), -9) for i in ORDER]); dye0 = np.array([extend(cd[:, i], A(V3["channel_density"])[:, i] if neg_film else None) for i in ORDER]); dye = dye0
    if kind == "film":
        sens, dye = sheet_colours(stock, sens, dye0)
        if "dyes" not in SHEETS.get(stock, {}): dye = dye0
    if stock in ("kodak_vision3_250d", "kodak_verita_200d"): dye = dye0/dye0.max(1)[:, None]+vision3_dyes()
    layers = [{"name": n, "log_sensitivity": arr(s, 3), "dye": arr(q)} for n, s, q in zip(NAMES, sens, dye)]
    def dev(name, s, ei=None):
        q = subs(s); tone = SHEETS.get(stock if name == "Normal" else f"{stock} {name}", {}).get("tone")
        if kind == "film" and (tone or dye is not dye0):
            h = np.linspace(-4, 5, 361); old = np.stack([curve(h, v) for v in q], 1); full = np.array([sum(v[0] for v in u) for u in q])
            if slide: new, _ = layer_curves(stock, h, full-old, dye0, dye, dmin, tone, "A"); new = new.max(0)-new
            else: new, _ = layer_curves(stock, h, old, dye0, dye, dmin, tone, "M")
            q = [as_sublayers(h, np.maximum.accumulate(v)) for v in new.T]
        return {"name": name, **({"ei": ei} if ei else {}), "layers": [sublayers(v) for v in q]}
    p = {"schema": 1, "id": stock, "name": name, "maker": maker, "kind": kind, "process": process,
         "polarity": "reversal" if info["type"] == "positive" else "negative",
         "view": "reflection" if info["support"] == "paper" else "transmission",
         "iso": iso, "h_mid": 1.0,                                  # source curves have mid grey at log exposure 0
         "balance_illuminant": {"D55": "D55", "T": "3200K", "TH-KG3": "3200K"}[info["reference_illuminant"]],
         "default_print": "generic_lab_scan" if process == "C-41" else info["target_print"], "layers": layers,
         "dmin": arr(dmin),
         "base": {"thickness_um": 100, "index": 1.65} if stock.startswith(("kodak_portra", "kodak_ektar_")) else {"thickness_um": 125, "index": 1.48},
         "developments": [dev("Normal", stock)]+[dev(n, s, ei) for n, s, ei in PUSH.get(stock, [])],
         "coupling": {"matrix": [[0.0]*3]*3, "sigma_um": 12}, "quality": "sheet",
         "sources": {"license": CREDIT, "curves": "read from the manufacturer's sheet" if kind == "film" and "tone" in SHEETS.get(stock, {}) else "manufacturer's sheet, via spektrafilm",
                     "sensitivity": "read from the manufacturer's sheet" if kind == "film" and "sensitivity" in SHEETS.get(stock, {}) else "manufacturer's sheet, via spektrafilm",
                     "dyes": ("read from the manufacturer's sheet" if dye is not dye0 and "dyes" in SHEETS.get(stock, {}) else "spektrafilm, changed like the three Vision3 films with printed dye curves" if dye is not dye0 and stock not in SHEETS else "spektrafilm, which fits the sheet's neutral")+("; beyond the sheet's range, Vision3 250D shape" if neg_film else "")}}
    if kind == "print": del p["default_print"], p["base"], p["iso"]
    if stock in ("kodak_2383", "kodak_2393"):           # Kodak H-61B: cinema labs print a grey card as a neutral of visual density 1.0
        from reference import CMF, ILL
        light = CMF[:, 1]*ILL["D50"]; p["grey_card"] = round(float(.1*light.sum()/(light@10.0**-dmin)), 4); p["sources"]["grey card"] = "laboratory aim density: neutral, visual density 1.0 (Kodak H-61B)"
    save(kind, p); return p

def no_remjet():
    """Vision3 500T sold without its rem-jet backing and processed in C-41 (CineStill 800T type)."""
    p = json.loads((ROOT/"profiles/film/kodak_vision3_500t.json").read_text("utf-8"))
    p |= {"id": "vision3_500t_no_remjet", "name": "500T without rem-jet", "maker": "Kodak-derived", "process": "C-41", "iso": 800,
          "default_print": "generic_lab_scan", "quality": "estimated"}
    crystals.set_halation(p, crystals.vision3()["kodak_vision3_500t"], "none")
    for l in p["developments"][0]["layers"]:
        for s in l["sublayers"]: s["center"], s["width"] = round(s["center"]/1.15, 4), round(s["width"]/1.15, 4)
    p["sources"] |= {"curves": "Vision3 500T with contrast raised 15% as a stand-in for C-41 processing (estimated)", "halation": "calculated: the crystals' light absorption and a bare base"}
    save("film", p)

def blue_glow():
    """A film that cannot exist: the no-rem-jet film with its layers in reverse order, so the glow reaches the blue layer first."""
    f = ROOT/"profiles/film/vision3_500t_no_remjet.json"; p = json.loads(f.read_text("utf-8"))
    q = [(l["halation"], l["back_density"]) for l in p["layers"]]
    for l, v in zip(p["layers"], q[::-1]): l["halation"], l["back_density"] = v
    p |= {"id": "vision3_500t_blue_glow", "name": "500T blue glow (imaginary)"}
    p["sources"] |= {"halation": "imaginary: the glow of the no-rem-jet film with the layer order reversed. No such film exists"}
    save("film", p)

if __name__ == "__main__":
    for s in FILM: build(s, "film")
    for s in FILM: crystals.colour(s)               # grain, sharpness and interaction from published measurements
    for s in PRINT: build(s, "print")
    no_remjet()
    blue_glow()
    from chemistry import write_baths
    write_baths()
    print(len(FILM)+2, "films,", len(PRINT), "print materials")
