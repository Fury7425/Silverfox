"""Build core/data/spectra.csv (380-780 nm, 5 nm) from the CIE tables in sources/cie."""
import numpy as np
from common import ROOT, WL
t = lambda f: np.loadtxt(ROOT/"sources/cie"/f, delimiter=",")
cols = []
for f in ("CIE_xyz_1931_2deg.csv", "CIE_std_illum_D50.csv", "CIE_illum_D55.csv", "CIE_std_illum_D65.csv"):
    a = t(f); cols += [np.interp(WL, a[:, 0], a[:, i]) for i in range(1, a.shape[1])]
m = np.column_stack([WL]+cols)
white = lambda i: (lambda X: X/X[1])(m[:, 1:4].T @ m[:, i])
for n, i, ref in (("D50", 4, (0.96422, 0.82521)), ("D55", 5, (0.95682, 0.92149)), ("D65", 6, (0.95047, 1.08883))):
    w = white(i); print(n, w.round(5)); assert abs(w[0]-ref[0]) < 1e-3 and abs(w[2]-ref[1]) < 1e-3
np.savetxt(ROOT/"core/data/spectra.csv", m, delimiter=",", fmt="%.7g", header="nm,x,y,z,D50,D55,D65 (CIE 1931 2 deg observer; source: CIE open data, CC BY-SA 4.0)", comments="# ")
