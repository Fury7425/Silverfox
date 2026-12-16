"""Digitise the black-and-white data sheets in sources/sheets, fit them, write film and paper profiles.

Curve points come from the PDF's own drawing paths, so they are exact to the printed line. Raw points are saved
in sources/digitised/<id>.json: those are the source, the profile JSON is generated.
"""
import json
import numpy as np
from PIL import Image
from scipy.optimize import least_squares
import pdfvec
from common import ROOT, WL, curve, fit_cdfs, grains, sublayers, arr, save

SHEETS = ROOT/"sources/sheets"
PAGES, CACHE = {}, {}

def path(pdf, page, idx):
    key = (pdf, page)
    if key not in CACHE: CACHE[key] = pdfvec.load(SHEETS/f"{pdf}.pdf", page)[0]
    return max(CACHE[key][idx]["pts"], key=len)

def cal(v, a, b):                 # a, b = (position on page, value)
    return a[1]+(np.asarray(v)-a[0])*(b[1]-a[1])/(b[0]-a[0])

def read(pdf, page, idx, xa, xb, ya, yb):
    p = path(pdf, page, idx); x, y = cal(p[:, 0], xa, xb), cal(p[:, 1], ya, yb)
    o = np.argsort(x, kind="stable"); x, y = x[o], y[o]
    k = np.r_[True, np.diff(x) > 1e-6]; return x[k], y[k]

def spread(x, y, slope=None):
    """Put a sensitivity curve on the 81-point grid; beyond its ends continue the end slope, falling at least 0.02/nm in the red."""
    out = np.interp(WL, x, y)
    hi = WL > x[-1]; s = min(-0.02, (y[-1]-np.interp(x[-1]-6, x, y))/6); out[hi] = y[-1]+s*(WL[hi]-x[-1])
    return out                    # below the first point np.interp holds the end value

def kodak_sens(curves):
    """Mean shape of the D=0.3 and D=1.0 curves (log, per unit energy). Where only one exists, use it with the mean offset."""
    ys = [np.interp(WL, *c, left=np.nan, right=np.nan) for c in curves]; both = ~np.isnan(ys[0]) & ~np.isnan(ys[1])
    off = np.mean((ys[0]-ys[1])[both]); y = np.nanmean([ys[0], ys[1]+off], axis=0); ok = ~np.isnan(y)
    y = spread(WL[ok].astype(float), y[ok]); return y-y.max()

def wedge_sens(x, y):
    """Ilford prints wedge spectrograms made with 2850 K light; dividing that light out gives sensitivity per unit energy."""
    x, y = x[(y > 0.02)], y[(y > 0.02)]
    planck = lambda nm: nm**-5.0/np.expm1(1.4387769e7/(nm*2850.0))
    y = spread(x, y-np.log10(planck(x)/planck(560.0))); return y-y.max()

def fit_mtf(f, m, gamma):
    """Spec 6.4: scatter sigma, inhibition m and inhibitor spread from the MTF curve. Returns um, log-exposure/density, um."""
    g = lambda f, s: np.exp(-2*np.pi**2*(s*1e-3*f)**2)
    mod = lambda x: g(f, x[0])*(1-x[1]*gamma*g(f, x[2]))/(1-x[1]*gamma)
    r = least_squares(lambda x: np.log(mod(x))-np.log(m), (4, 0.1, 15), bounds=((0.5, 0.0, 6), (12, 0.6, 60)))
    return r.x, float(np.sqrt(np.mean((mod(r.x)-m)**2)))

KODAK = {
 "kodak_tri_x_400": dict(name="Tri-X 400", iso=400, rms=0.017, pdf="kodak_trix400_F-4017", doc="Kodak F-4017 (2016)",
    curves=dict(page=7, x=((366.4, -4), (550.9, 1)), y=((538.0, 0), (722.5, 4))),
    devs=[("Normal", None, 103, "T-MAX Developer, 6 min 20 C"), ("Push +2", 1600, 104, "T-MAX Developer, 9 min 20 C (8 3/4 recommended)")],
    sens=dict(page=7, idx=(74, 75), x=((86.9, 250), (287.4, 750)), y=((349.0, 0), (500.3, 4))),
    mtf=dict(page=7, idx=33, x=((84.8, 0), (229.7, 2)), y=((558.2, 0), (691.8, 2)))),
 "kodak_tmax_100": dict(name="T-MAX 100", iso=100, rms=0.008, pdf="kodak_tmax100_F-4016", doc="Kodak F-4016 (2018)",
    curves=dict(page=8, x=((355.8, -4), (540.3, 1)), y=((87.7, 0), (272.2, 3))),
    devs=[("Normal", None, 176, "T-MAX Developer, 7 min 20 C (7 1/2 recommended)"), ("Push +2", 400, 179, "T-MAX Developer, 12 min 20 C (12 1/4 recommended)")],
    sens=dict(page=8, idx=(79, 80), x=((74.6, 250), (275.1, 750)), y=((142.0, -2), (293.5, 2))),
    mtf=dict(page=8, idx=35, x=((71.2, 0), (216.1, 2)), y=((378.9, 0), (512.6, 2)))),
 "kodak_tmax_400": dict(name="T-MAX 400", iso=400, rms=0.010, pdf="kodak_tmax400_F-4043", doc="Kodak F-4043 (2016)",
    curves=dict(page=8, x=((356.7, -4), (541.2, 1)), y=((551.7, 0), (736.2, 4))),
    devs=[("Normal", None, 42, "T-MAX Developer, 5 min 24 C (5 1/2 recommended)"), ("Push +2", 1600, 43, "T-MAX Developer, 7 min 24 C (7 1/4 recommended)"),
          ("Push +3", 3200, 44, "T-MAX Developer, 9 min 24 C (8 1/4 recommended)")],
    sens=dict(page=7, idx=(106, 107), x=((361.6, 250), (562.1, 750)), y=((170.5, 0), (322.1, 4))),
    mtf=dict(page=7, idx=88, x=((360.9, 0), (506.7, 2)), y=((390.4, 0), (523.4, 2))))}

# speed: the ISO speed that places the sheet's *relative* exposure axis. ISO 6: 0.1 above fog is reached at 0.8/S lux-seconds.
ILFORD = {
 "ilford_pan_f_plus": dict(name="Pan F Plus 50", iso=50, rms=(0.0060, "Tri-X's 17 scaled by speed"), pdf="ilford_panf", curve=(4, 220, (326.3, 0), (490.0, 4), (417.4, 0), (542.3, 3)),
    sens=(1, 3, (353.6, 400), (485.3, 650), (559.9, .5), (585.3, 1)), dev="ILFOTEC HC 1+31, 4 min 20 C"),
 "ilford_fp4_plus": dict(name="FP4 Plus 125", iso=125, rms=(0.0095, "Tri-X's 17 scaled by speed"), pdf="ilford_fp4", curve=(4, 231, (328.0, 0), (492.6, 4), (157.1, 0), (279.4, 3)),
    sens=(1, 34, (354.2, 400), (484.1, 650), (386.8, .5), (413.1, 1)), dev="ILFOTEC HC 1+31, 8 min 20 C"),
 "ilford_hp5_plus": dict(name="HP5 Plus 400", iso=400, rms=(0.017, "Tri-X 400's value"), pdf="ilford_hp5", curve=(5, 122, (326.5, 0), (490.9, 4), (406.5, 0), (487.3, 2)),
    sens=(1, 9, (353.2, 400), (483.9, 650), (378.7, .5), (404.4, 1)), dev="ILFOTEC HC 1+31, 6 1/2 min 20 C"),
 "ilford_delta_100": dict(name="Delta 100", iso=100, rms=(0.008, "T-MAX 100's value"), pdf="ilford_delta100",
    points=[(0, .086), (1, .086), (1.5, .12), (2, .33), (2.5, .64), (3, 1.0), (3.5, 1.43), (4, 1.83)],       # [eye] raster chart, +-0.03
    sens=(1, 33, (348.5, 400), (480.1, 650), (498.1, .5), (526.6, 1)), dev="ID-11 stock, 8 1/2 min 20 C"),
 "ilford_delta_400": dict(name="Delta 400", iso=400, rms=(0.010, "T-MAX 400's value"), pdf="ilford_delta400", curve=(6, 64, (71.1, 0), (235.7, 4), (405.4, 0), (526.9, 3)),
    sens=(1, 4, (339.9, 400), (469.8, 650), (496.2, .5), (522.5, 1)), dev="ID-11 stock, 8 min 24 C"),
 "ilford_delta_3200": dict(name="Delta 3200", iso=3200, speed=1000, rms=(0.018, "above Tri-X; no published figure"), pdf="ilford_delta3200", curve=(6, 21, (85.6, 0), (250.1, 4), (621.6, 0), (743.0, 3)),
    extra=[("Pull to EI 800", 800, 20, "ILFOTEC DD-X 1+4, 7 min 20 C"), ("Push to EI 6400", 6400, 22, "ILFOTEC DD-X 1+4, 12 min 20 C"), ("Push to EI 12500", 12500, 23, "ILFOTEC DD-X 1+4, 16 min 20 C (17 recommended)")],
    sens=(1, 9, (354.1, 400), (484.0, 650), (512.4, .5), (538.7, 1)), dev="ILFOTEC DD-X 1+4, 9 min 20 C (9 1/2 recommended)"),
 "ilford_xp2_super": dict(name="XP2 Super 400", iso=400, process="C-41", rms=(0.0076, "C-41 speed rule, spec 4.5"), pdf="ilford_xp2", curve=(2, 11, (327.5, 0), (491.2, 4), (267.5, 0), (389.1, 3)),
    sens=(2, 1, (113.8, 400), (244.2, 650), (645.7, 0), (697.7, 1)), dev="C-41")}   # axis unlabelled on this sheet: HP5's scale assumed

def film(fid, s, sens, devs, mtf, sources, raw):
    layers = [{"name": "silver image" if s.get("process") != "C-41" else "dye image", "log_sensitivity": arr(np.maximum(sens, -9), 3), "dye": [1.0]*81,
               "scatter": {"amount": 1.0, "sigma_um": round(mtf[0], 2)}, "halation": 0.02}]
    out, fog = [], None
    for n, (name, ei, (h, d), note) in enumerate(devs):
        f = float(d.min()); fog = f if fog is None else fog
        k = 3 if len(h) > 12 else 2
        subs, err = fit_cdfs(h, d-f, k, headroom=0.0 if s.get("shoulder") else 0.3)
        at = 10/(ei or s["iso"]); g = float(curve(np.log10(at), subs))
        slope = float((curve(np.log10(at)+.15, subs)-curve(np.log10(at)-.15, subs))/.3)
        print(f"  {fid:20s} {name:16s} fit rms {err:.3f}  fog {f:.2f}  mid grey +{g:.2f}  slope {slope:.2f}  max {sum(t[0] for t in subs):.2f}")
        rms = s["rms"] if isinstance(s["rms"], float) else s["rms"][0]
        out.append({"name": name, **({"ei": ei} if ei else {}), "note": note, "layers": [sublayers(subs, grains(subs, rms, 1.0))]})
    p = {"schema": 1, "id": fid, "name": s["name"], "maker": fid.split("_")[0].capitalize(), "kind": "film", "process": s.get("process", "B&W"),
         "polarity": "negative", "view": "transmission", "iso": s["iso"], "h_mid": None, "balance_illuminant": "D55", "default_print": "ilford_multigrade_iv_rc",
         "layers": layers, "dmin": [round(fog, 4)]*81, "base": {"thickness_um": 125, "index": 1.48}, "developments": out,
         "coupling": {"matrix": [[round(mtf[1], 4)]], "sigma_um": round(mtf[2], 1)}, "grain": {"uniformity": 0.9, "cloud_um": 1.5}, "quality": "sheet", "sources": sources}
    save("film", p)
    (ROOT/"sources/digitised").mkdir(exist_ok=True)
    (ROOT/"sources/digitised"/f"{fid}.json").write_text(json.dumps({k: [np.round(a, 4).tolist() for a in v] for k, v in raw.items()}), encoding="utf-8")

def kodak(fid, s):
    c, q, m = s["curves"], s["sens"], s["mtf"]
    devs = [(n, ei, read(s["pdf"], c["page"], i, *c["x"], *c["y"]), note) for n, ei, i, note in s["devs"]]
    sc = [read(s["pdf"], q["page"], i, *q["x"], *q["y"]) for i in q["idx"]]
    lf, lm = read(s["pdf"], m["page"], m["idx"], *m["x"], *m["y"]); f, t = 10**lf, 10**lm/100
    h, d = devs[0][2]; gamma = float(np.polyfit(*(lambda k: (h[k], d[k]))((d > d.min()+.4) & (d < d.min()+1.2)), 1)[0])
    x, err = fit_mtf(f, t, gamma); print(f"{fid}: MTF peak {t.max()*100:.0f}% at {f[t.argmax()]:.0f} c/mm -> scatter {x[0]:.1f} um, inhibition {x[1]:.2f}, spread {x[2]:.0f} um, fit rms {err:.3f}")
    film(fid, s, kodak_sens(sc), devs, x, {"curves": s["doc"]+", vector data", "sensitivity": "mean of the D=0.3 and D=1.0 curves", "grain": f"published diffuse rms granularity {s['rms']*1000:.0f}",
         "scatter, interaction": "fitted to the published MTF curve", "halation": "starting estimate"}, {"sens03": sc[0], "sens10": sc[1], "mtf": (f, t), **{n: v for n, _, v, _ in devs}})

def ilford(fid, s):
    if "curve" in s:
        pg, idx, xa, xb, ya, yb = s["curve"]; main = read(s["pdf"], pg, idx, xa, xb, ya, yb)
    else: main = tuple(np.array(s["points"]).T); s["iso_note"] = "read by eye from a raster chart"
    h, d = main; fog = d.min(); i0 = np.where(d <= fog+0.02)[0][-1]
    shift = np.log10(0.8/s.get("speed", s["iso"]))-np.interp(fog+0.1, d[i0:], h[i0:])
    devs = [("Normal", None, (h+shift, d), s["dev"])]
    for n, ei, i, note in s.get("extra", []):
        hh, dd = read(s["pdf"], pg, i, xa, xb, ya, yb); devs.append((n, ei, (hh+shift, dd), note))
    sp = read(s["pdf"], *s["sens"]); s["shoulder"] = d[-1]-np.interp(h[-1]-0.2, h, d) < 0.05
    film(fid, s, wedge_sens(*sp), devs, (4.0, 0.10, 12.0), {"curves": "Ilford technical information sheet, "+s.get("iso_note", "vector data")+"; exposure axis placed with the ISO speed point",
         "sensitivity": "wedge spectrogram at 2850 K, light source divided out", "grain": "estimated: "+s["rms"][1], "scatter, interaction, halation": "starting estimates"},
         {"wedge": sp, **{n: v for n, _, v, _ in devs}})

def paper():
    """Multigrade IV RC. Grades 4 and 5 are vector paths, 00 to 3 an image made of strips."""
    pdf = pdfvec.Pdf((SHEETS/"ilford_mgiv_rc.pdf").read_bytes()); im = []; pdfvec.draw(pdf, pdf.pages()[1], im)
    k = 10; x0, top = 373.74, 516.68; cv = np.full((1034, 1204), 255, np.uint8)
    for n, m in im:
        o = pdf.objs[n]; w, h = int(o["Width"]), int(o["Height"]); d = np.frombuffer(pdf.stream(n), np.uint8)
        if len(d) < w*h*3: continue
        r = np.array(Image.fromarray(d[:w*h*3].reshape(h, w, 3)[..., 0]).resize((max(1, round(m[0, 0]*k)), max(1, round(m[1, 1]*k))), 0))
        yy, xx = round((top-m[2, 1]-m[1, 1])*k), round((m[2, 0]-x0)*k); t = cv[yy:yy+r.shape[0], xx:xx+r.shape[1]]; t[:] = r[:t.shape[0], :t.shape[1]]
    X = lambda px: cal(x0+px/k, (352.9, 1), (475.7, 4)); Y = lambda py: cal(top-py/k, (415.5, 0), (497.1, 2))
    grades = {g: [] for g in ("3", "2", "1", "0", "00")}
    for py in range(192, 1000):
        dark = cv[py] < 128
        if dark.mean() > 0.5: continue
        for gx in (2, 205, 406, 608, 811, 1013): dark[max(0, gx-4):gx+5] = False
        if 222 < py < 256: dark[[c for a, b in ((548, 576), (612, 640), (690, 712), (764, 792), (892, 944)) for c in range(a, b)]] = False
        e = np.flatnonzero(np.diff(np.r_[0, dark.astype(int), 0])); runs = [(a, b) for a, b in zip(e[::2], e[1::2]) if b-a > 2]
        if py < 560:                                        # above the crossing: five separate lines, 3 is leftmost
            if len(runs) == 5:
                for g, (a, b) in zip(grades, runs): grades[g].append((X((a+b)/2), Y(py)))
        elif py > 800 and runs:                             # below it: a fan; outer edges are 00 (left) and 3 (right)
            a, b = runs[0][0]+4, runs[-1][1]-4
            for n, g in enumerate(("00", "0", "1", "2", "3")): grades[g].append((X(a+(b-a)*n/4), Y(py)))
        elif py < 640 and runs:                             # lines merging: only the outer edges are certain
            grades["3"].append((X(runs[0][0]+4), Y(py))); grades["00"].append((X(runs[-1][1]-4), Y(py)))
        elif py > 660 and runs:                             # the crossing itself: all grades share one line
            for g in grades: grades[g].append((X((runs[0][0]+runs[-1][1])/2), Y(py)))
    for g, px in zip(grades, (600, 660, 740, 810, 990)):    # flat top, where the line is horizontal
        grades[g] += [(X(px+d), Y(187)) for d in range(30, 400, 10)]
    p = path("ilford_mgiv_rc", 2, 26); q = np.c_[cal(p[:, 0], (352.9, 1), (475.7, 4)), cal(p[:, 1], (270.9, 0), (352.5, 2))]
    i = int(np.argmin(q[:, 0])); halves = [q[:i+1], q[i:]]; halves.sort(key=lambda a: np.interp(1.2, np.sort(a[:, 1]), np.sort(a[:, 0])))
    grades["5"], grades["4"] = halves[0].tolist(), halves[1].tolist()
    iso_r = {"00": 180, "0": 160, "1": 130, "2": 110, "3": 90, "4": 60, "5": 40}; devs, raw = [], {}
    for g in ("2", "00", "0", "1", "3", "4", "5"):
        a = np.array(sorted(grades[g])); subs, err = fit_cdfs(a[:, 0], np.maximum(a[:, 1], 0), 3); raw[g] = a.T
        mx = sum(t[0] for t in subs); hh = np.linspace(-1, 6, 7000); pp = curve(hh, subs)
        r = 100*(np.interp(.9*mx, pp, hh)-np.interp(.04, pp, hh))
        print(f"  Multigrade grade {g:2s} fit rms {err:.3f}  Dmax {mx:.2f}  exposure range {r:.0f} (sheet: ISO R {iso_r[g]})")
        devs.append({"name": f"Grade {g}", "layers": [sublayers(subs)]})
    save("print", {"schema": 1, "id": "ilford_multigrade_iv_rc", "name": "Multigrade IV RC", "maker": "Ilford", "kind": "print", "process": "B&W", "polarity": "negative", "view": "reflection",
        "h_mid": 1.0, "balance_illuminant": "3200K", "layers": [{"name": "silver image", "log_sensitivity": arr(np.where(WL <= 540, 0.0, -0.08*(WL-540.0)), 3), "dye": [1.0]*81}],
        "dmin": [0.06]*81, "developments": devs, "coupling": {"matrix": [[0.0]], "sigma_um": 12}, "quality": "sheet",
        "sources": {"curves": "Ilford Multigrade IV RC sheet; 4 and 5 vector, 00 to 3 from its image", "sensitivity": "simplified blue-green response; it has no effect on a neutral silver negative", "base": "assumed 0.06, cancels in viewing"}})
    (ROOT/"sources/digitised/ilford_multigrade_iv_rc.json").write_text(json.dumps({k: [np.round(a, 4).tolist() for a in v] for k, v in raw.items()}), encoding="utf-8")

if __name__ == "__main__":
    for i, s in KODAK.items(): kodak(i, s)
    for i, s in ILFORD.items(): ilford(i, s)
    paper()
