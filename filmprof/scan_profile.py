"""A generic lab-scan output: narrow-band light through the negative, inverted to a screen image.

Not fitted to any real scanner (spec 7.5 needs real lab scans for that), so quality is "estimated".
Colour comes from the film; only the tone curve and the three reading bands are choices.
"""
import numpy as np
from common import WL, arr, save, sublayers
band = lambda c, s: arr(np.maximum(-0.5*((WL-c)/s)**2/np.log(10), -9), 3)          # [start] near the ISO Status M peaks
SPILL = 0.045                                                                       # [start] channel overlap; keeps saturation natural
block = lambda a, b: arr(SPILL+(1-SPILL)*(1/(1+np.exp(-(WL-a)/2.5)))*(1/(1+np.exp((WL-b)/2.5))))
CURVE = [(0.60, -0.42, 0.34), (1.00, 0.10, 0.30), (0.85, 0.62, 0.34)]               # [start]
save("print", {"schema": 1, "id": "generic_lab_scan", "name": "Lab scan (generic)", "maker": "Silverfox", "kind": "print", "process": "Scan", "polarity": "negative", "view": "transmission",
    "h_mid": 1.0, "balance_illuminant": "3200K",
    "layers": [{"name": n, "log_sensitivity": band(*b), "dye": block(*d)} for n, b, d in (("blue channel", (445, 15), (300, 490)), ("green channel", (535, 15), (490, 585)), ("red channel", (645, 15), (585, 900)))],
    "dmin": [0.0]*81, "developments": [{"name": "Normal", "layers": [sublayers(CURVE)]*3}], "coupling": {"matrix": [[0.0]*3]*3, "sigma_um": 12},
    "quality": "estimated", "sources": {"all": "designed for Silverfox, not fitted to a real scanner"}})
