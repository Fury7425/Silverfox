import sys, time; sys.path.insert(0, "filmprof")
import numpy as np, glob, pathlib
from reference import *
t = time.time(); s, e = spectra_table(); print("upsample %.1fs; Lab err median %.4f, share<1: %.3f, max %.1f" % (time.time()-t, np.median(e), (e<1).mean(), e.max()))
inner = e[:, 20:, 20:]; print("  moderately saturated part: max err %.3f" % inner.max())
ev = np.arange(-4, 5); print("\nGrey scale through film and default print: L* and chroma at", ev, "EV around mid grey")
for f in sorted(glob.glob("profiles/film/*.json")):
    F = Material(pathlib.Path(f).stem, 0, "film"); pid = F.p["default_print"]; K = Material(pid, 0, "print") if pid else None
    g = np.repeat((MID*2.0**ev)[:, None], 3, 1); E = expose(F, g); a = film_dye(F, E); X = finish(F, K, a); L = lab(X, WD50)
    print(f"{F.p['id']:26s} E@mid {E[4].round(3)} L", L[:,0].round(0).astype(int), "C", np.hypot(L[:,1], L[:,2]).round(1), "" if K is None else balance(F,K).round(2))
