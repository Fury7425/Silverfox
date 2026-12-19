"""How far each film is from its published measurements.

  python fidelity.py            one line per film, all in per cent

Tones: rms distance from the published density curves, per cent of the density range. Sharpness: rms distance from the MTF curve, in points of
100 % response, from 2.5 to 80 cycles/mm. Grain: distance from the published rms figure or, for Vision3, rms distance over the whole
exposure range; the single figure is met exactly by construction. Sensitivity and dyes: see colours(). A dash means nothing is published for this film; its values are borrowed or estimated and cannot be scored.
"""
import json, sys
import numpy as np
import crystals as C
from common import ROOT, curve
from reference import Material

SHEETS = json.loads((ROOT/"sources/digitised/colour_curves.json").read_text("utf-8"))
def tones(p):
    """Blue, green and red density (or silver density) against exposure."""
    pid, F = p["id"], Material(p["id"], 0, "film"); tone = SHEETS.get(pid, {}).get("tone")
    if F.n == 1:
        d = json.loads((ROOT/f"sources/digitised/{pid}.json").read_text("utf-8")); x, y = map(np.array, d["Normal"]); y = y-y.min(); e = np.interp(x, F.hh, F.P[:, 0])-y; return 100*np.sqrt(np.mean(e**2))/np.ptp(y)
    net = C.seen(F, F.dye(F.P)); net = net-net.min(0)
    if tone:
        x, y = np.array(tone["logE"]), np.stack([np.array(tone[c])-tone[c][0] for c in C.COLOURS], 1); at = lambda t: np.stack([np.interp(x+t, F.hh, q) for q in net.T], 1); t = min(np.arange(-5, 2, .01), key=lambda t: ((at(t)-y)**2).sum()); e = at(t)-y
    else:                                              # only spektrafilm's reading of the sheet
        import from_spektrafilm as S
        L = S.load(pid)["data"]; q = np.stack([curve(F.hh, v) for v in S.subs(pid)], 1); d0 = np.array([S.extend(np.array(L["channel_density"], float)[:, i], np.array(S.V3["channel_density"], float)[:, i] if not F.rev else None) for i in S.ORDER]); g = C.sheets.density((F.amax-q if F.rev else q)@d0+F.dmin, C.status(F)); y = g-g.min(0); e = (net-y)[np.abs(F.hh) < 2.5]
    return 100*np.sqrt(np.mean(e**2))/np.ptp(y)
def colours(p):
    """Light sensitivity (per cent, down to a thirtieth of the peak) and dye curves (per cent of the peak) against the sheet's printed charts."""
    own, F = SHEETS.get(p["id"], {}), Material(p["id"], 0, "film"); out = [None, None]
    if "sensitivity" in own:
        e = []
        for l, q in zip(p["layers"], own["sensitivity"].values()): v = np.array(q["log"]); d = np.interp(q["nm"], C.WL, l["log_sensitivity"])-v; k = v > v.max()-1.5; e.append(d[k]-d[k].mean())
        out[0] = 100*(10**np.sqrt(np.mean(np.concatenate(e)**2))-1)
    if "dyes" in own:
        e = []
        for l, q in zip(p["layers"], own["dyes"].values()): v = np.array(q["density"]); d = np.interp(q["nm"], C.WL, l["dye"]); e.append(d*(d@v)/(d@d)/v.max()-v/v.max())
        out[1] = 100*np.sqrt(np.mean(np.concatenate(e)**2))
    return out
def sharp(p):
    m = C.MEASURED.get(p["id"], {}).get("mtf"); F = Material(p["id"], 0, "film")
    if not m and F.n == 3: return None
    if F.n == 1:
        d = json.loads((ROOT/f"sources/digitised/{p['id']}.json").read_text("utf-8"))
        if "mtf" not in d: return None
        f, T = map(np.array, d["mtf"]); k = f <= 81; f, T = f[k], T[k][:, None]/T[k][:3].mean()
    else: f = np.array(m["frequency"]); T = np.array([np.array(m[c])/m[c][0] for c in C.COLOURS]).T if "blue" in m else np.array(m["visual"])[:, None]/np.mean(m["visual"][:3])
    return 100*float(np.sqrt(np.mean((C.model_mtf(F, f, visual="blue" not in (m or {}) and F.n == 3)-T)**2)))
def grain(p):
    m = C.MEASURED.get(p["id"], {}); F = Material(p["id"], 0, "film")
    if "rms" in m: return 100*C.rms_error(p["id"])
    return None

if __name__ == "__main__":
    show = lambda v: "    -" if v is None else f"{v:5.2f}"
    print(f"{'':24s} tones  sharpness  grain  sensitivity  dyes   (per cent)")
    for f in sorted((ROOT/"profiles/film").glob("*.json")):
        p = json.loads(f.read_text("utf-8"))
        if not p["id"].startswith("vision3"): r = [tones(p), sharp(p), grain(p), *colours(p)]; print(f"{p['id']:24s} {show(r[0])}      {show(r[1])}  {show(r[2])}        {show(r[3])} {show(r[4])}", flush=True)
