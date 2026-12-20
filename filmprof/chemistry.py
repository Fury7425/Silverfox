"""Development as chemistry: time, temperature, agitation and developer change how many crystals develop, and how far.

  python chemistry.py            fit the law and test it on measured curves
  python chemistry.py baths      write the developers and times each film can be developed with into the profiles

The law, for one crystal:
 1. It starts to develop at a random moment. The rate grows with the photons it caught: (photons / 6.5) ^ ORDER. Crystals that
    caught none start too, at a small fog rate. Longer development therefore lets crystals with fewer photons in: speed and fog rise.
 2. Once started it turns to silver, ever slower as it is used up: 1 - (1 - t / life) ^ LAW. Longer development gives more silver
    per crystal: contrast rises.
 3. In colour film the oxidised developer makes dye, and runs short of coupler the more it makes: dye = full (1 - exp(-c g)) / (1 - exp(-c)).
 4. Temperature, agitation and developer only set the speed of the clock (Arrhenius for temperature).
Time u is counted in normal development times, after a short lag in which the solution soaks into the layer.
"""
import json
import numpy as np
from scipy.optimize import minimize, least_squares
from scipy.special import ndtr
from scipy.stats import poisson
from common import ROOT
import crystals as C

ORDER, LAW = 1.5, 2
KNEE = 6.5                      # photons at which half the crystals have started after one normal development, as in crystals.THRESHOLD
_k = np.arange(0, 600); _x = np.linspace(-1.6, 3.4, 126); _s = np.exp(2*C.LN_SPREAD*C._X[::4]); _w = C._W[::4]/C._W[::4].sum(); _s = _s/(_s*_w).sum()
_photons = np.einsum("xsk,s->xk", np.array([[poisson.pmf(_k, 10**x*s) for s in _s] for x in _x]), _w); _many = 1-_photons.sum(1)
H = np.linspace(-4, 4, 321)

def silver(u, life, rate):
    """Mean share of silver after u normal times in crystals that start at `rate` per normal time."""
    rate = np.atleast_1d(rate).astype(float); t = (np.arange(400)+.5)*u/400; d = u/800
    start = np.exp(-np.outer(rate, t-d))-np.exp(-np.outer(rate, t+d)); return start@(1-np.clip(1-(u-t)/life, 0, 1)**LAW)
def response(u, life, fog, hot=1., order=ORDER):
    """Development of one emulsion against log10 photons, as (height, centre, width) of a normal curve, and the fog height. hot: fog rate relative to the clock."""
    r = fog*hot+(_k/KNEE)**order*np.log(2); s = silver(u, life, r); f = _photons@s+_many*s[-1]; base = s[0]; f = (f-base)/(f[-1]-base)
    q = np.interp((.1587, .5, .8413), f, _x); return s[-1]-base, q[1], (q[2]-q[0])/2, base
def change(u, life, fog, hot=1., order=ORDER):
    """How an emulsion differs from normal development: silver factor, shift of its centre in log exposure, width factor, added fog as a share of the normal silver."""
    a, b = response(u, life, fog, hot, order), response(1., life, fog, 1., order); return a[0]/b[0], a[1]-b[1], a[2]/b[2], (a[3]-b[3])/b[0]

def emulsion(width, c, fog0, how):
    """One emulsion (normal dye curve of this width, centred on 0; coupler exhaustion c; fog) developed differently: factor on its dye, shift, width factor, new fog, new c.
    A crystal that develops further grows its cloud into fresh coupler, so dye goes up with silver (the measured films ask for this); only more clouds compete for it."""
    k, shift, wide, extra = how; extra = extra/k; c = max(c, 1e-3); K = -np.expm1(-c); base = -np.expm1(-c*fog0)/K; h = H*width*1.4
    grown = -np.log1p(-(base+(1-base)*ndtr(h/width))*K)/c                                   # developed share against exposure, fog included
    g = np.interp((h-shift)/wide, h, grown)+extra; dye = -np.expm1(-c*np.maximum(g, 0))/K; y = (dye-dye[0])/(dye[-1]-dye[0]); q = np.interp((.1587, .5, .8413), y, h)
    top = 1+extra; return k*(dye[-1]-dye[0])/(1-base), q[1], (q[2]-q[0])/2/width, max(fog0+extra, 0)/top, c*top
def develop(layers, hows, slide=False):
    """A profile's development, developed differently: one `change` per layer. The crystals stay the same. Slide film: the light's crystals develop first, what is left over makes the dye."""
    out = []
    for l, how in zip(layers, hows):
        c, fog = l.get("exhaustion", 0), l.get("fog", 0); subs = []
        for s in l["sublayers"]:
            if slide: k, shift, wide = 1., how[1], how[2]; f1, c1 = fog, c
            else: k, shift, wide, f1, c1 = emulsion(s["width"], c, fog, how)
            subs.append({**s, "amount": s["amount"]*k, "center": s["center"]+shift, "width": s["width"]*wide})
        out.append({**l, "sublayers": subs, "fog": f1, "exhaustion": c1 if c > 0 else 0.})
    return out
def clouds(layer, h):
    """Dye of a layer against exposure, without fog, and the fog's own dye."""
    c, fog = max(layer.get("exhaustion", 0), 1e-3), layer.get("fog", 0); b = np.expm1(-c*fog)/np.expm1(-c); q = sum(s["amount"]*ndtr((h-s["center"])/s["width"]) for s in layer["sublayers"]); return q, sum(s["amount"] for s in layer["sublayers"])*b/(1-b)

# ---- what a darkroom can change
AGITATION = {"normal": 1., "gentle": .87, "continuous": 1.18}      # speed of the clock. Gentle: once a minute, Kodak's small- against large-tank times; continuous: Ilford's "up to 15 % less time"
def speed(bath, celsius, key="energy"): return float(np.exp(bath[key]*1000/8.314*(1/(bath["celsius"]+273.15)-1/(celsius+273.15))))
def clock(bath, minutes=None, celsius=None, agitation="normal"):
    """Development in normal times, and how much faster fog forms than the clock runs."""
    t, c = minutes or bath["minutes"], bath["celsius"] if celsius is None else celsius
    return float(np.clip((t*speed(bath, c)*AGITATION[agitation]-bath["lag"])/(bath["minutes"]-bath["lag"]), .05, 6)), speed(bath, c, "fog_energy")
def process(p, bath=0, minutes=None, celsius=None, agitation="normal"):
    """The normal development of a profile, done in another bath, time, temperature or agitation."""
    b = p["baths"][bath]; u, hot = clock(b, minutes, celsius, agitation); d = p["developments"][0]
    return {**d, "layers": develop(d["layers"], [change(u, b["life"], b["fog"], hot, b["order"])]*len(d["layers"]), p["polarity"] == "reversal")}

# Speed-up with heat, kJ/mol. Black and white: from Kodak's times at 18 to 24 C for Tri-X. ECN-2: from Kodak's density plots. C-41: from CineStill's chart.
HEAT = {"D-76": 68, "D-76 1+1": 42, "ID-11": 68, "XTOL": 68, "XTOL 1+1": 50, "T-MAX": 46, "T-MAX RS": 37, "HC-110 B": 70, "DD-X": 60}
TIMES = {       # minutes at 20 C in a small tank, from the film's own sheet
 "kodak_tri_x_400": {"T-MAX": 6, "D-76": 6.75, "D-76 1+1": 9.75, "XTOL": 7, "XTOL 1+1": 9, "HC-110 B": 3.75, "T-MAX RS": 4.5},
 "kodak_tmax_100": {"D-76": 6.5, "T-MAX": 7.5, "XTOL": 7.25, "HC-110 B": 5.25}, "kodak_tmax_400": {"D-76": 7.5, "D-76 1+1": 10.25, "XTOL": 6.5, "XTOL 1+1": 9.25, "HC-110 B": 5.5},
 "ilford_pan_f_plus": {"ID-11": 6.5, "D-76": 6.5, "DD-X": 8, "XTOL": 6.75, "T-MAX": 4}, "ilford_fp4_plus": {"ID-11": 8.5, "D-76": 8, "XTOL": 8.5, "T-MAX": 8}, "ilford_hp5_plus": {"ID-11": 7.5, "D-76": 7.5, "DD-X": 9, "XTOL": 8, "T-MAX": 6.5},
 "ilford_delta_100": {"ID-11": 8.5, "D-76": 9, "DD-X": 12, "XTOL": 7.5, "T-MAX": 7}, "ilford_delta_400": {"ID-11": 9.5, "D-76": 9.5, "DD-X": 8, "XTOL": 7.5, "T-MAX": 6.5}, "ilford_delta_3200": {"ID-11": 10.5, "D-76": 10.5, "DD-X": 9.5, "XTOL": 7.5, "T-MAX": 8.5}}
FITTED = {("kodak_tri_x_400", "T-MAX"): (2.5, 0, .034), ("kodak_tri_x_400", "D-76"): (2.9, 0, .057), ("kodak_tmax_100", "D-76"): (2.5, 1.6, .0005), ("kodak_tmax_400", "D-76"): (3.4, 2.1, .021)}      # life, lag in minutes, fog rate, from fit_silver()
def baths(p):
    make = lambda name, minutes, celsius, energy, fog_energy, order, life, lag, fog, source: dict(name=name, minutes=minutes, celsius=celsius, energy=energy, fog_energy=fog_energy, order=order, life=life, lag=lag, fog=fog, source=source)
    if p["process"] == "ECN-2": return [make("ECN-2", 3., 41.1, 70, 294, 1.5, 3.4, 0, .0058, "fitted to Kodak's density plots for Vision3 200T (Module 8, figures 8-1 and 8-2)")]
    if p["process"] == "C-41": return [make("C-41", 3.25, 37.8, 122, 294, 1.5, 3.4, 0, .006, "the law of ECN-2; it gives Portra 800's published push curves within 2 %. Heat: CineStill Cs41 chart; fog with heat: as in ECN-2")]
    if p["process"] == "E-6": return [make("E-6 first developer", 6., 38., 68, 0, .5, .9, 0, .002, "set so that 8 minutes gain one stop, as Kodak's E100 sheet says; heat: as D-76 (assumed)")]
    out = []
    for dev, minutes in TIMES.get(p["id"], {}).items():
        own = FITTED.get((p["id"], dev)); like = own or next((v for (f, _), v in FITTED.items() if f == p["id"]), (2.8, .5, .02)); out.append(make(dev, minutes, 20., HEAT[dev], 0, 1.5, like[0], min(like[1], minutes/4), like[2], "time from the sheet; law "+("fitted to this film's curves at several times" if own else "as this film in another developer" if p["id"].startswith("kodak") else "typical of the three Kodak films that could be measured")))
    return out

# ---- tests against measured film
ECN2 = json.loads((ROOT/"sources/digitised/colour_development.json").read_text("utf-8")); SHEETS = json.loads((ROOT/"sources/digitised/colour_curves.json").read_text("utf-8"))
def net(F, dev, h):
    """Blue, green and red density at log exposures h, above the film's own base, fog included."""
    q = [clouds(l, h) for l in dev]; q0 = [clouds(l, np.array([-9.]))[1] for l in F.p["developments"][0]["layers"]]; return C.seen(F, np.stack([a+b-b0 for (a, b), b0 in zip(q, q0)], 1))-C.seen(F, np.zeros(3))
def fit_ecn2(verbose=True):
    """200T at five developer times: one life, lag and fog rate for all layers, and the three unknown exposures of the control strip."""
    from reference import Material
    F = Material("kodak_vision3_200t", 0, "film"); dev = F.p["developments"][0]["layers"]; E = ECN2["time"]; want = np.array([[[np.nan if v is None else v for v in E[c][n]] for c in C.COLOURS] for n in ("clear", "low", "middle", "high")]); ok = np.isfinite(want)
    def model(x):
        life, lag, fog = np.exp(x[0]), x[1], np.exp(x[2]); h = np.r_[-9., F.h0+np.sort(x[3:6])]; a = net(F, dev, h)
        return np.stack([net(F, develop(dev, [change(max(t/60-lag, .05)/(3-lag), life, fog)]*3), h)-a for t in ECN2["time_s"]], -1)
    res = lambda x: np.r_[((model(x)-want)[ok])/.01, .5*x[1]]
    b = min((least_squares(res, [np.log(g), .3, -4., -.6, .6, 1.6], bounds=([0, 0, -9, -2, -1, 0], [3.5, 1.5, -1, 1, 2, 3]), diff_step=1e-2, x_scale=[1, 1, 1, .5, .5, .5]) for g in (3.,)), key=lambda r: r.cost); m = model(b.x); e = np.sqrt(np.mean((m-want)[ok]**2))
    if verbose:
        print(f"Vision3 200T in ECN-2, 2:20 to 3:40: rms error {e:.4f} D of changes up to {np.nanmax(np.abs(want)):.2f}; life {np.exp(b.x[0]):.2f} normal times, lag {b.x[1]*60:.0f} s, fog rate {np.exp(b.x[2]):.4f}, strip at {np.round(b.x[3:6], 2)} log exposure from grey", flush=True)
        if verbose > 1: [print(f"   {n:7s} simulated", a.round(3).tolist(), "\n           measured ", w.round(3).tolist()) for n, a, w in zip(("clear", "low", "middle", "high"), m, want)]
    return b.x, e
def fit_push(verbose=True):
    """Portra 800, normal and pushed one and two stops in C-41: the sheet's three sets of curves. Unknown: how much longer each push is, life, lag-free, fog."""
    from reference import Material
    F = Material("kodak_portra_800", 0, "film"); dev = F.p["developments"][0]["layers"]; T = [SHEETS[k]["tone"] for k in ("kodak_portra_800", "kodak_portra_800 Push +1", "kodak_portra_800 Push +2")]; Y = [np.stack([np.array(t[c])-t[c][0] for c in C.COLOURS], 1) for t in T]; L = np.array(T[0]["logE"])      # the three charts' clear film differs at random, so only what light adds is compared
    t0 = min(np.arange(-4, 0, .02), key=lambda t: ((net(F, dev, L+t+F.h0)-Y[0])**2).sum())
    def model(x): return [n-n[0] for u, t in zip(x[2:], T[1:]) for n in [net(F, develop(dev, [change(u, np.exp(x[0]), np.exp(x[1]))]*3), np.array(t["logE"])+t0+F.h0)]]
    b = least_squares(lambda x: np.r_[np.concatenate([(m-y).ravel() for m, y in zip(model(x), Y[1:])])/.03, .3*(x[0]-1)], [1., -4., 1.2, 1.45], bounds=([0, -9, 1, 1], [3.5, -1, 2.5, 4]), diff_step=1e-2); m = model(b.x); e = [np.sqrt(np.mean((a-y)**2)) for a, y in zip(m, Y[1:])]
    if verbose: print(f"Portra 800 pushed: rms error {e[0]:.3f} and {e[1]:.3f} D; life {np.exp(b.x[0]):.2f}, fog rate {np.exp(b.x[1]):.4f}, push times {b.x[2]:.2f} and {b.x[3]:.2f} x normal (3:45 and 4:15 would be 1.15 and 1.31 plus lag); error without any law {[round(float(np.sqrt(np.mean((Y[0]-y)**2))), 3) for y in Y[1:]]}", flush=True)
    return b.x, e

def fit_heat(x):
    """200T at five developer temperatures, with everything else known from the time series: how the clock and the fog speed up."""
    from reference import Material
    F = Material("kodak_vision3_200t", 0, "film"); dev = F.p["developments"][0]["layers"]; E = ECN2["temperature"]; want = np.array([[[np.nan if v is None else v for v in E[c][n]] for c in C.COLOURS] for n in ("clear", "low", "middle", "high")]); ok = np.isfinite(want)
    life, fog, h = np.exp(x[0]), np.exp(x[2]), np.r_[-9., F.h0+np.sort(x[3:6])]; a = net(F, dev, h); K = (np.array(ECN2["temperature_F"])-32)/1.8+273.15; heat = 1000/8.314*(1/K[2]-1/K)
    model = lambda e: np.stack([net(F, develop(dev, [change(np.exp(e[0]*v), life, fog, np.exp(e[1]*v))]*3), h)-a for v in heat], -1); b = least_squares(lambda e: (model(e)-want)[ok]/.01, [68., 60.], diff_step=.02)
    print(f"Vision3 200T at 102 to 110 F: rms error {np.sqrt(np.mean((model(b.x)-want)[ok]**2)):.4f} D; the clock's activation energy {b.x[0]:.0f} kJ/mol, the fog's {b.x[1]:.0f} more"); return b.x
def fit_silver(life=None, fit=True):
    """Kodak's Tri-X and T-MAX curves at several times. One set of crystals per film and developer; unknown: life, lag, fog."""
    from common import fit_cdfs, curve
    data, out = json.loads((ROOT/"sources/digitised/silver_development.json").read_text("utf-8"))["families"], []
    for name, v in data.items():
        F = [(c["minutes"], (np.array(c["logE"]), np.array(c["density"]))) for c in v["curves"]]; i0 = v["normal"]; tn, (h0, d0) = F[i0]; subs, _ = fit_cdfs(h0, d0-d0.min(), 3, headroom=.3); span = max(np.ptp(d) for _, (_, d) in F)
        def err(v, full=False):
            lf, lag, fog = (life or np.exp(v[0])), np.clip(v[1], 0, 2.5), np.exp(np.clip(v[2], -9, -2)); e = []
            for t, (h, d) in F: k, sh, wd, ex = change(max(t-lag, .1)/(tn-lag), lf, fog); e.append(np.sqrt(np.mean((curve(h, [(a*k, c+sh, w*wd) for a, c, w in subs])+ex*sum(a for a, _, _ in subs)+d0.min()-d)**2)))
            return e if full else np.sqrt(np.mean(np.square(e)))+.02*max(0, -v[1])+.02*max(0, v[1]-2.5)
        b = min((minimize(err, [np.log(3.), l, -4.5], method="Nelder-Mead", options=dict(maxiter=120, xatol=.02, fatol=1e-4)) for l in (.3, 1.2)), key=lambda r: r.fun); e = err(b.x, True); out.append(e)
        print(f"  {name:20s} times {[t for t, _ in F]}: rms {[round(v, 3) for v in e]} D = {100*np.sqrt(np.mean(np.square(e)))/span:.1f} % of range; life {life or np.exp(b.x[0]):.2f}, lag {np.clip(b.x[1], 0, 2.5):.2f} min, fog rate {np.exp(np.clip(b.x[2], -9, -2)):.4f}", flush=True)
    return out

def write_baths():
    from common import save
    for f in sorted((ROOT/"profiles/film").glob("*.json")):
        p = json.loads(f.read_text("utf-8")); p["baths"] = baths(p); save("film", p); print(f"{p['id']:26s}", ", ".join(f"{b['name']} {b['minutes']:g} min at {b['celsius']:g} C" for b in p["baths"]) or "none: this process was never done at home")
    from crystal_counts import FILE, put
    if FILE.exists(): put()

if __name__ == "__main__":
    import sys
    if sys.argv[1:] == ["baths"]: write_baths(); sys.exit()
    x, _ = fit_ecn2(2); fit_heat(x); fit_push()
    print("black and white, own life"); fit_silver(); print("black and white, life of the colour film"); fit_silver(float(np.exp(x[0])))
