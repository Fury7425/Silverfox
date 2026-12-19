"""Read light sensitivity, dye colours and density curves straight from the vector charts of Kodak's data sheets.

Writes sources/digitised/colour_curves.json: from_spektrafilm.py puts these in place of spektrafilm's readings, fidelity.py checks against them.
Layer order everywhere: blue, green, red (yellow, magenta, cyan dye).
"""
import json
import numpy as np
import pdfvec
from common import ROOT, WL

S = ROOT/"sources/sheets"
P160, P400, P800, EKTAR, GOLD, ULTRA, E100 = "kodak_portra_160_E-4051", "kodak_portra_400_E-4050", "kodak_portra_800_E-4040", "kodak_ektar_E-4046", "kodak_gold_200_E-7022", "kodak_ultramax_400_E-7023", "kodak_e100_E-4000"
V50, V200, V500 = "kodak_vision3_50d_H-1-5203t", "kodak_vision3_200t_H-1-5213t", "kodak_vision3_500t_H-1-5219t"
# film: sheet, page, curve numbers on the page
SENS = {"kodak_portra_160": (P160, 4, (50, 51, 52)), "kodak_portra_400": (P400, 4, (52, 54, 53)), "kodak_portra_800": (P800, 4, (65, 66, 67)), "kodak_ektar_100": (EKTAR, 4, (49, 50, 51)), "kodak_ultramax_400": (ULTRA, 4, (50, 51, 52)),
        "kodak_ektachrome_100": (E100, 4, (40, 39, 41)), "kodak_vision3_50d": (V50, 4, (96, 94, 95)), "kodak_vision3_200t": (V200, 4, (102, 101, 103)), "kodak_vision3_500t": (V500, 4, (126, 127, 128))}
# single dyes; then page x of 400 nm and points per 100 nm
DYES = {"kodak_vision3_50d": (V50, 5, (32, 31, 30), 81.4, 46.1), "kodak_vision3_200t": (V200, 5, (31, 33, 32), 78.0, 46.1), "kodak_vision3_500t": (V500, 5, (28, 29, 30), 82.0, 46.1), "kodak_ektachrome_100": (E100, 4, (73, 76, 77), 70.6, 66.83)}
# density against log exposure; then points per decade
TONE = {"kodak_portra_160": (P160, 4, (32, 33, 34), 36.9), "kodak_portra_400": (P400, 4, (34, 35, 36), 36.9), "kodak_portra_800": (P800, 4, (11, 12, 13), 36.9), "kodak_portra_800 Push +1": (P800, 4, (27, 28, 29), 36.9), "kodak_portra_800 Push +2": (P800, 4, (45, 46, 47), 36.9),
        "kodak_ektar_100": (EKTAR, 4, (32, 33, 34), 36.9), "kodak_gold_200": (GOLD, 4, (36, 37, 38), 46.1), "kodak_ultramax_400": (ULTRA, 4, (33, 34, 35), 36.9),
        "kodak_vision3_50d": (V50, 4, (78, 77, 76), 38.3), "kodak_vision3_200t": (V200, 4, (64, 63, 62), 38.3), "kodak_vision3_500t": (V500, 4, (110, 109, 111), 38.3)}
TEXT_Y, TEXT_NM = 2.3, 12.5                     # axis numbers sit 2.3 pt below their line and start 12.5 nm left of it

# Densitometer responses, log10 every 10 nm (ISO 5-3). Typed from memory; they bring nine sheets and their dye curves to agree within 5 %.
BANDS = {"M": ((410, (2.103, 4.111, 4.632, 4.871, 5, 4.955, 4.743, 4.343, 3.743, 2.990, 1.852)), (470, (1.152, 2.207, 3.156, 3.804, 4.272, 4.626, 4.872, 5, 4.995, 4.818, 4.458, 3.915, 3.172, 2.239, 1.070)),
               (620, (2.109, 4.479, 5, 4.899, 4.578, 4.252, 3.875, 3.491, 3.099, 2.687, 2.269, 1.859, 1.449, 1.054))),
         "A": ((410, (3.602, 4.819, 5, 4.912, 4.620, 4.040, 2.989, 1.566, .165)), (500, (1.650, 3.822, 4.782, 5, 4.906, 4.644, 4.221, 3.609, 2.766, 1.579)), (600, (2.568, 4.638, 5, 4.871, 4.604, 4.286, 3.900, 3.551, 3.165, 2.776, 2.383)))}
def _band(start, v): w = 10**np.interp(WL, start+10*np.arange(len(v)), v, left=-9, right=-9); return w/w.sum()
BANDS = {k: np.array([_band(*b) for b in v]) for k, v in BANDS.items()}
def density(D, status="M"):
    """Blue, green and red density of spectral densities D (..., 81), as a densitometer reads them."""
    return -np.log10(np.maximum(10.0**-D@BANDS[status].T, 1e-30))
def slopes(D, dyes, status="M"):
    """Blue, green, red density (rows) gained per unit of each dye (columns) around the spectral densities D."""
    T = 10.0**-D[..., None, :]*BANDS[status]; return (T/T.sum(-1, keepdims=True))@dyes.T

def number(t):
    try: return float(t.strip())
    except ValueError: return None
def curves(pdf, page, idx):
    P, T = pdfvec.load(S/f"{pdf}.pdf", page); c = [max(P[i]["pts"], key=len) for i in idx]; c = [a[np.argsort(a[:, 0], kind="stable")] for a in c]; b = np.vstack(c); return c, T, b.min(0), b.max(0)
def heights(T, lo, hi, left, top):
    """The vertical axis: numbers standing in one column left of the curves."""
    t = [(t[1]+TEXT_Y, number(t[2]), t[0]) for t in T if number(t[2]) is not None and abs(number(t[2])) < 6 and lo[0]-left < t[0] < lo[0]-9 and lo[1]-45 < t[1] < hi[1]+top]
    col = max(t, key=lambda a: sum(abs(a[2]-b[2]) < 3 for b in t))[2]; t = np.array([a[:2] for a in t if abs(a[2]-col) < 3]); return np.polyfit(t[:, 0], t[:, 1], 1)

def main():
    out = {}
    for f, (pdf, page, idx) in SENS.items():
        c, T, lo, hi = curves(pdf, page, idx); ky = heights(T, lo, hi, 110, 60)
        nm = np.array([(t[0], number(t[2])) for t in T if t[2].strip() in ("350", "400", "450", "500", "550", "600", "650") and lo[1]-60 < t[1] < lo[1] and lo[0]-60 < t[0] < hi[0]+40]); kx = np.polyfit(nm[:, 0], nm[:, 1], 1); s = {}
        for n, a in zip(("blue", "green", "red"), c):
            x, y = np.polyval(kx, a[:, 0])-TEXT_NM, np.polyval(ky, a[:, 1]); w = WL[(WL >= x[0]) & (WL <= x[-1])]; s[n] = {"nm": w.tolist(), "log": np.interp(w, x, y).round(3).tolist()}
        out.setdefault(f, {})["sensitivity"] = s
    for f, (pdf, page, idx, at, per) in DYES.items():
        c, T, lo, hi = curves(pdf, page, idx); ky = heights(T, lo, hi, 25, 90); s = {}
        for n, a in zip(("yellow", "magenta", "cyan"), c):
            x, y = 400+100*(a[:, 0]-at)/per, np.polyval(ky, a[:, 1]); w = WL[(WL >= x[0]-.6) & (WL <= min(x[-1]+.6, 700))]; s[n] = {"nm": w.tolist(), "density": np.interp(w, x, y).round(4).tolist()}
        out.setdefault(f, {})["dyes"] = s
    for f, (pdf, page, idx, per) in TONE.items():
        c, T, lo, hi = curves(pdf, page, idx); T = [t for t in T if t[2].strip() in ("0.0", "1.0", "2.0", "3.0", "4.0") and t[1] > lo[1]-18]; ky = heights(T, lo, hi, 60, 90); x = np.linspace(lo[0], hi[0], 81)
        out.setdefault(f, {})["tone"] = {"logE": ((x-x[0])/per).round(4).tolist(), **{n: np.polyval(ky, np.interp(x, a[:, 0], a[:, 1])).round(4).tolist() for n, a in zip(("blue", "green", "red"), c)}}
    return out

if __name__ == "__main__":
    o = main(); (ROOT/"sources/digitised/colour_curves.json").write_text(json.dumps(o), encoding="utf-8")
    for f, v in o.items():
        print(f"{f:26s}", "; ".join(f"{k}: "+" ".join(f"{n} {max(c[q]):.2f} at {c['nm'][int(np.argmax(c[q]))]} nm" for n, c in v[k].items()) for k, q in (("sensitivity", "log"), ("dyes", "density")) if k in v), "; density "+" ".join(f"{v['tone'][c][0]:.2f}-{v['tone'][c][-1]:.2f}" for c in ("blue", "green", "red")) if "tone" in v else "")
