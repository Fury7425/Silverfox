"""Digitise published sharpness (MTF) and grain (rms, 48 um aperture) from the colour sheets in sources/sheets.

Writes sources/digitised/colour_image_structure.json: the numbers crystals.py and from_spektrafilm.py build on.
Layer order everywhere: blue, green, red.
"""
import json
import numpy as np
import pdfvec
from common import ROOT

S = ROOT/"sources/sheets"; F_OUT = np.array([2.5, 3.2, 4, 5, 6, 7.5, 9, 11, 13, 15.5, 18, 21, 24, 28, 32, 36, 40, 45, 50, 55, 60, 65, 70, 75, 80.])
CACHE = {}
def curves(pdf, page):
    if (pdf, page) not in CACHE: CACHE[pdf, page] = pdfvec.load(S/f"{pdf}.pdf", page)[0]
    return CACHE[pdf, page]
def line(pdf, page, i, sub=None):
    p = curves(pdf, page)[i]["pts"]; a = max(p, key=len) if sub is None else sorted((q for q in p if len(q) > 20), key=lambda q: q[len(q)//2, 1])[sub]
    return a[np.argsort(a[:, 0], kind="stable")]

# pdf, page, curve numbers (blue, green, red), position of the 10 % and 100 % lines. All Kodak curves run from 2.5 to 80 cycles/mm.
KODAK_MTF = {
 "kodak_vision3_50d": ("kodak_vision3_50d_H-1-5203t", 3, None, 368.5, 435.0), "kodak_vision3_200t": ("kodak_vision3_200t_H-1-5213t", 3, None, 342.2, 408.7),
 "kodak_vision3_500t": ("kodak_vision3_500t_H-1-5219t", 3, None, 368.7, 435.2), "kodak_portra_400": ("kodak_portra_400_E-4050", 4, (115, 116, 117), 352.8, 424.9),
 "kodak_portra_160": ("kodak_portra_160_E-4051", 4, (113, 114, 115), 355.1, 421.6), "kodak_portra_800": ("kodak_portra_800_E-4040", 5, (81, 82, 83), 359.8, 426.2),
 "kodak_ektar_100": ("kodak_ektar_E-4046", 4, (114, 115, 116), 347.3, 413.8), "kodak_ektachrome_100": ("kodak_e100_E-4000", 3, (47, 48, 49), 578.7, 645.1)}
# 250D's charts are pictures: read by eye, about 4 %
V250 = {"frequency": [2.5, 5, 10, 20, 28, 40, 50, 60, 70, 80], "blue": [100, 100, 105, 103, 93, 77, 64, 53, 44, 38], "green": [100, 100, 102, 94, 82, 65, 53, 46, 41, 37], "red": [103, 100, 98, 78, 63, 42, 30, 23.5, 19, 16]}
# rms curves: pdf, page, density curves (b, g, r), rms curves, log positions of 0.001 and 0.1, positions of density 0 and 3
KODAK_RMS = {
 "kodak_vision3_500t": ("kodak_vision3_500t_H-1-5219t", (45, 46, 47), ((48, None), (49, 1), (49, 0)), (447.0, 563.2), (447.0, 630.8)),
 "kodak_vision3_50d": ("kodak_vision3_50d_H-1-5203t", (52, 50, 51), ((49, None), (48, None), (47, None)), None, None),
 "kodak_vision3_200t": ("kodak_vision3_200t_H-1-5213t", (60, 59, 58), ((57, None), (56, None), (3, None)), None, None)}
V250_RMS = {"logE": [0, .5, 1, 1.3, 1.5, 1.8, 2, 2.3, 2.7, 3, 3.5, 4, 4.5, 5], "density": {"blue": [1.01, 1.01, 1.05, 1.13, 1.21, 1.37, 1.5, 1.7, 1.93, 2.1, 2.41, 2.67, 2.88, 2.99], "green": [.6, .6, .62, .67, .74, .92, 1.07, 1.28, 1.52, 1.7, 2.02, 2.33, 2.58, 2.7], "red": [.23, .23, .25, .3, .37, .51, .64, .83, 1.05, 1.19, 1.46, 1.71, 1.91, 2.02]},
    "rms": {"blue": [.0115, .0118, .0145, .0162, .016, .0155, .014, .0123, .0126, .0137, .0125, .0108, .0088, .006], "green": [.005, .0056, .0062, .0082, .0095, .0085, .0078, .0071, .0061, .0064, .007, .0062, .0054, .0046], "red": [.0049, .0052, .0058, .0088, .0106, .0087, .0079, .0069, .0058, .0054, .0052, .0046, .0044, .0042]}}
# Fuji Professional Data Guide (2005), one visual MTF curve per film: page, curve, rms x 1000, x of 1 and 100 c/mm, y of 10 and 100 %
FUJI = {"fujifilm_velvia_100": (24, 52, 8, (373.6, 454.1), (108.9, 154.0)), "fujifilm_provia_100f": (25, 51, 8, (372.6, 452.5), None), "fujifilm_pro_400h": (30, 59, 4, (374.0, 454.2), None),
        "fujifilm_xtra_400": (33, 35, 4, (80.3, 160.7), (110.6, 154.8)), "fujifilm_c200": (32, 61, 4, (371.7, 456.2), (108.8, 155.0))}   # C200: the guide's Superia 200, its nearest relative
# Print Grain Index at 4.4x. Ektar's 4.4x figure is only "less than 25": its 8.8x figure (38) less the 21.7 the Portra films add from 4.4x to 8.8x.
PGI = {"kodak_portra_160": 28, "kodak_portra_400": 37, "kodak_portra_800": 48, "kodak_gold_200": 44, "kodak_ultramax_400": 46, "kodak_ektar_100": 16.3}

def main():
    out = {}
    for f, (pdf, page, idx, y10, y100) in KODAK_MTF.items():
        if idx is None:                                 # Vision3: the three curves that end at 80 c/mm, ordered by their height there
            c = [i for i, p in enumerate(curves(pdf, page)) if not p["fill"] and max(map(len, p["pts"]), default=0) > 20]; idx = sorted(c, key=lambda i: -line(pdf, page, i)[-1, 1]); assert len(idx) == 3, (f, idx)
        m = {}
        for n, i in zip(("blue", "green", "red"), idx):
            a = line(pdf, page, i); lf = np.interp(a[:, 0], (a[0, 0], a[-1, 0]), np.log10((2.5, 80))); m[n] = np.round(10**(1+(np.interp(np.log10(F_OUT), lf, a[:, 1])-y10)/(y100-y10)), 1).tolist()
        out[f] = {"mtf": {"frequency": F_OUT.tolist(), **m}, "mtf_source": pdf}
    out["kodak_vision3_500t"]["mtf_note"] = "The sheet prints the R and B labels the other way round; 50D, 200T and 250D all have blue sharpest, red softest, so the labels are taken as swapped."
    out["kodak_vision3_250d"] = {"mtf": V250, "mtf_source": "kodak_vision3_250d_H-1-5207, read by eye"}
    for f, (pdf, di, gi, ry, dy) in KODAK_RMS.items():
        _, T = pdfvec.load(S/f"{pdf}.pdf", 4); ax = {float(t[2]): t[1] for t in T if 250 < t[0] < 262 and t[2].strip() in ("0.001", "0.002", "0.003", "0.004", "0.005", "0.006", "0.01", "0.02", "0.03", "0.04", "0.05", "0.10", ".001")}
        k = np.polyfit([y for y in ax.values()], np.log10(list(ax)), 1); off = 2.3          # text sits 2.3 pt below its tick
        ys = {t[2].strip(): t[1] for t in T if 45 < t[0] < 60 and t[2].strip() in ("0.0", "1.0", "2.0", "3.0")}; kd = np.polyfit(list(ys.values()), [float(v) for v in ys], 1)
        D = [line(pdf, 4, i) for i in di]; x = np.linspace(D[0][0, 0], D[0][-1, 0], 51); R = [line(pdf, 4, i, s) for i, s in gi]
        out[f] |= {"rms": {"logE": np.linspace(0, 5, 51).round(2).tolist(), "density": {n: np.round(np.polyval(kd, np.interp(x, a[:, 0], a[:, 1])-off), 3).tolist() for n, a in zip(("blue", "green", "red"), D)},
                           "rms": {n: np.round(10**np.polyval(k, np.interp(x, a[:, 0], a[:, 1])-off), 5).tolist() for n, a in zip(("blue", "green", "red"), R)}}, "rms_source": pdf+", curves at 48 um"}
        print(f, "rms axis fit", np.round(10**(np.polyval(k, list(ax.values()))-np.log10(list(ax))), 2))
    out["kodak_vision3_250d"] |= {"rms": V250_RMS, "rms_source": "kodak_vision3_250d_H-1-5207, read by eye"}
    out["kodak_ektachrome_100"] |= {"rms_visual": .008, "rms_at": "gross visual density 1.0", "rms_source": "kodak_e100_E-4000"}
    g = "fujifilm_professional_data_guide_2005"; fuji = {}
    for f, (page, i, rms, x, y) in FUJI.items():
        P = curves(g, page)
        if y is None:                                   # the 7, 10, 20, 30, 50, 70 and 100 % lines, recognised by their spacing
            H = sorted({round(float(q[0, 1]), 1) for p in P for q in p["pts"] if len(q) == 2 and abs(q[0, 1]-q[1, 1]) < .1 and 95 < q[0, 1] < 170 and np.ptp(q[:, 0]) > 40 and q[0, 0] > 345})
            y = next((a, b) for a in H for b in H if b > a and all(min(abs(a+(b-a)*(np.log10(v)-1)-h) for h in H) < .8 for v in (20, 30, 50, 70)) and 40 < b-a < 50)
        a = line(g, page, i); lf, m = np.interp(a[:, 0], x, (0, 2)), 10**(1+(a[:, 1]-y[0])/(y[1]-y[0])); lo, hi = 10**lf[0], 10**lf[-1]
        F = F_OUT[(F_OUT >= lo*.98) & (F_OUT <= hi*1.02)]
        fuji[f] = {"mtf": {"frequency": F.tolist(), "visual": np.round(np.interp(np.log10(F), lf, m), 1).tolist()}, "mtf_source": f"{g}, page {page}",
                   "rms_visual": rms/1000, "rms_at": "density 1.0" if f in ("fujifilm_velvia_100", "fujifilm_provia_100f") else "1.0 above minimum density", "rms_source": f"{g}, page {page}"}
    out |= fuji
    out["fujifilm_c200"]["note"] = "Values of Fujicolor Superia 200 (2005 guide), the nearest film with published grain."
    out["pgi_at_4.4x"] = PGI
    return out

if __name__ == "__main__":
    o = main(); (ROOT/"sources/digitised/colour_image_structure.json").write_text(json.dumps(o, indent=1), encoding="utf-8")
    for f, v in o.items():
        if "mtf" in v: print(f"{f:22s} MTF at 40 and 80 c/mm:", {n: (np.interp(40, v['mtf']['frequency'], c).round(), c[-1]) for n, c in v["mtf"].items() if n != "frequency"})
