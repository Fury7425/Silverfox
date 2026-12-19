"""Shared by the profile builders: wavelength grid, CDF curves, JSON output."""
import json, pathlib, time
import numpy as np
from scipy.optimize import least_squares
from scipy.stats import norm

ROOT = pathlib.Path(__file__).resolve().parent.parent
WL = np.arange(380, 781, 5)

def curve(h, subs):
    return sum(a*norm.cdf((np.asarray(h, float)[..., None]-c)/w)[..., 0] for a, c, w in subs)

def fit_cdfs(h, p, n, headroom=0.0):
    """Fit p(h) with n normal CDFs. headroom: least rise above the last point (sheet stops before the shoulder)."""
    h, p = np.asarray(h, float), np.asarray(p, float)
    top = p.max()
    def unpack(x): return np.exp(x[:n]), x[n:2*n], np.exp(x[2*n:])
    def res(x):
        a, c, w = unpack(x)
        short = max(0.0, top+headroom-a.sum())+max(0.0, a.sum()-top-1.0)   # extrapolated maximum stays within +1.0
        return np.r_[curve(h, zip(a, c, w))-p, 2*short, 1e-3*(w-0.5)]
    best = None
    for spread in (0.6, 0.9, 1.2):
        mid = np.interp(top/2, np.maximum.accumulate(p)+1e-9*np.arange(len(p)), h)
        x0 = np.r_[np.log(np.full(n, (top+headroom)/n)), mid+spread*(np.arange(n)-(n-1)/2), np.log(np.full(n, 0.45))]
        lo = np.r_[np.full(n, -5.0), np.full(n, h[0]-1), np.full(n, np.log(0.06))]
        hi = np.r_[np.full(n, 1.8), np.full(n, h[-1]+1.5), np.full(n, np.log(1.4))]
        s = least_squares(res, np.clip(x0, lo+1e-6, hi-1e-6), bounds=(lo, hi))
        if best is None or s.cost < best.cost: best = s
    a, c, w = unpack(best.x); o = np.argsort(c)
    subs = [(float(a[i]), float(c[i]), float(w[i])) for i in o]
    return subs, float(np.sqrt(np.mean((curve(h, subs)-p)**2)))

def sublayers(subs): return {"sublayers": [{"amount": round(a, 4), "center": round(c, 4), "width": round(w, 4)} for a, c, w in subs]}

def arr(x, n=4): return [round(float(v), n)+0.0 for v in x]

def save(kind, prof):
    f = ROOT/"profiles"/kind/f"{prof['id']}.json"
    txt = json.dumps(prof, ensure_ascii=False, indent=1)
    import re
    txt = re.sub(r"\[\s+([-\d.,\s e]+?)\s+\]", lambda m: "["+re.sub(r"\s+", "", m.group(1)).replace(",", ", ")+"]", txt)
    for wait in (.2, 1, 5, None):           # Windows virus scanning or indexing can hold a fresh file for a moment
        try: f.write_text(txt+"\n", encoding="utf-8", newline="\n"); break
        except OSError:
            if wait is None: raise
            time.sleep(wait)
    return f
