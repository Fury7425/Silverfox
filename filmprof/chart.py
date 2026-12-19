"""Compare the simulation with a real, measured film reproduction of a Macbeth ColorChecker.

  python chart.py [FILM PRINT]          the second half needs the chart's measured spectra in sources/sheets

Data: US 5,985,529 (Kodak), figure 4: the chart shot on Vision 500T 5279 at normal exposure, printed on conventional print film,
process ECP-2B. 5279 is the predecessor of today's Vision3 500T, so agreement can only be approximate.
"""
import json, sys
import numpy as np
from scipy.optimize import fsolve
from colour_sheets import density
from reference import *

DATA = json.loads((ROOT/"sources/digitised/colorchecker_vision500t.json").read_text("utf-8"))
NAMES, CHART, REAL = list(DATA["patches"]), np.array([v["chart_lab_d50"] for v in DATA["patches"].values()]), np.array([v["film_ab"] for v in DATA["patches"].values()])

def from_lab(L):
    f = (L[:, :1]+16)/116; f = np.c_[f[:, 0]+L[:, 1]/500, f[:, 0], f[:, 0]-L[:, 2]/200]; return np.where(f > 6/29, f**3, (116*f-16)*27/24389)*WD50
SPECTRA = ROOT/"sources/sheets/colorchecker_spectra.json"                 # BabelColor's measured averages; not ours to pass on, so not in the repository
def shoot(film, paper, strength=1.0, spectra=None, flare=.005):
    """Chart under the film's own light with a little lens flare, printed like a cinema lab does: grey card at status A densities 1.09 red, 1.06 green, 1.03 blue (Kodak H-61B)."""
    F, K = Material(film, 0, "film"), Material(paper, 0, "print"); rgb = np.maximum(from_lab(CHART)@(np.linalg.inv(R2020)@adapt(WD50, W65)).T, 0)
    E = expose(F, rgb, F.bal) if spectra is None else np.maximum((spectra*F.bal)@F.S.T/(F.S@F.bal), 1e-6)
    a = film_dye(F, (E+flare)/(1+flare/.18), None, inter=strength); grey = paper_log_exposure(F, K, F.dye(F.neutral(np.full((1, 3), F.h0))))
    s = fsolve(lambda b: density(K.density(K.neutral(grey+b)), "A")[0]-(1.03, 1.06, 1.09), balance(F, K, 0, None, strength)); return lab(view(K, K.neutral(paper_log_exposure(F, K, a)+s)), WD50)
def compare(L):
    d = L[:, 1:]-REAL; c, r = np.hypot(*L[:, 1:].T), np.hypot(*REAL.T); h = (np.degrees(np.arctan2(L[:, 2], L[:, 1])-np.arctan2(REAL[:, 1], REAL[:, 0]))+180) % 360-180
    return dict(chroma=c.mean()/r.mean(), error=float(np.hypot(*d.T).mean()), hue=float(np.abs(h).mean()), patches=np.c_[c/r, h])

if __name__ == "__main__":
    film, paper = sys.argv[1:3] if len(sys.argv) > 2 else ("kodak_vision3_500t", "kodak_2383"); true = None
    if SPECTRA.exists(): q = json.loads(SPECTRA.read_text("utf-8"))["patches"]; true = np.array([np.interp(WL, np.arange(380, 731, 10), q[n]) for n in NAMES])
    print(f"real print: mean chroma {np.hypot(*REAL.T).mean():.1f}, chart itself {np.hypot(*CHART[:, 1:].T).mean():.1f}; the chart differs from the print by {np.hypot(*(CHART[:, 1:]-REAL).T).mean():.1f}")
    for what, R in (("spectra guessed from the chart's colours, as for a photo", None), ("measured chart spectra", true)):
        if what[0] == "m" and true is None: continue
        print(what); [print(f"  interaction x{k}: chroma {r['chroma']:.2f} of real, a*b* error {r['error']:.1f}, hue error {r['hue']:.0f} deg") for k in (0, .5, 1, 1.25) for r in [compare(shoot(film, paper, k, R))]]; L = shoot(film, paper, 1, R)
        [print(f"    {n:14s} real {a:6.1f} {b:6.1f}   simulated {p[1]:6.1f} {p[2]:6.1f}   chroma x{q[0]:.2f} hue {q[1]:+.0f}") for n, (a, b), p, q in zip(NAMES, REAL, L, compare(L)["patches"])]
