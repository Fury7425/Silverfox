"""A generic lab-scan output: narrow-band light through the negative, inverted to a screen image.

No real scanner's data is behind it, so quality is "estimated". Reading bands and output colours were fitted so that a ColorChecker shot
on Portra 160, Portra 400 and Pro 400H comes out close to the real chart (a*b* error about 9; real Vision 500T prints are 10 away).
A lab scanner sets each channel's contrast for the film so that greys stay grey. Here one setting serves all films: the red channel's curve
is stretched to 1/1.107 of the contrast and the green one's raised by 1.6 %, which takes the pink highlights and blue shadows out of greys
from -4 to +3 stops (mean a*b* 3.6 -> 2.1 over Portra 160/400/800, Ektar, Gold, UltraMax, Pro 400H, C200 and Superia X-TRA 400).
The ColorChecker moves by about 0.5 a*b* units.
"""
import numpy as np
from common import WL, arr, save, sublayers
band = lambda c: arr(np.maximum(-0.5*((WL-c)/24.3)**2/np.log(10), -9), 3)
block = lambda a, b, spill: arr(spill+(1-spill)*(1/(1+np.exp(-(WL-a)/2.5)))*(1/(1+np.exp((WL-b)/2.5))))      # spill: channel overlap, keeps saturation natural
CURVE = [(0.60, -0.42, 0.34), (1.00, 0.10, 0.30), (0.85, 0.62, 0.34)]               # [start]
STRETCH = (1.0, 0.984, 1.107)                                                       # blue, green, red: log-exposure stretch of CURVE, fitted for neutral greys
curve = lambda k: sublayers([(a, c*k, w*k) for a, c, w in CURVE])
save("print", {"schema": 1, "id": "generic_lab_scan", "name": "Lab scan (generic)", "maker": "Silverfox", "kind": "print", "process": "Scan", "polarity": "negative", "view": "transmission",
    "h_mid": 1.0, "balance_illuminant": "3200K",
    "layers": [{"name": n, "log_sensitivity": band(b), "dye": block(*d)} for n, b, d in (("blue channel", 464, (300, 505, .1)), ("green channel", 525, (505, 589, 0)), ("red channel", 690, (589, 900, 0)))],
    "dmin": [0.0]*81, "developments": [{"name": "Normal", "layers": [curve(k) for k in STRETCH]}], "coupling": {"matrix": [[0.0]*3]*3, "sigma_um": 12},
    "quality": "estimated", "sources": {"all": "designed for Silverfox: fitted to reproduce a ColorChecker shot on three natural-colour films, not to a real scanner", "channel contrast": "fitted so that greys of nine colour negative films stay neutral, as a scanner's film setting does"}})
