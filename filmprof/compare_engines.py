"""Grade other open-source film simulations, and Silverfox, on the same published measurements.

  python compare_engines.py spektrafilm DIR     DIR: a checkout of github.com/andreavolpato/spektrafilm, its packages installed
  python compare_engines.py fotufilm DIR        DIR: a checkout of github.com/DhaliwalX/fotufilm-engine. Only its film data: the engine does not build on Windows
  python compare_engines.py silverfox

spektrafilm and Silverfox are run as black boxes: flat greys, sine patterns and a colour chart go in, density comes out and is read the
way the manufacturer read it. Sharpness: a grey pattern of weak sine waves. Grain: 4096 spots of 48 um on a flat field.
Nothing of the other projects is copied here; their code is only called.
"""
import json, sys
from pathlib import Path
import numpy as np
from common import ROOT, WL
import colour_sheets as sheets, crystals as C

CURVES = json.loads((ROOT/"sources/digitised/colour_curves.json").read_text("utf-8")); NAMES = C.COLOURS
from reference import CMF, ILL
def visual(D): V = CMF[:, 1]*ILL["D50"]; return -np.log10(10.0**-D@V/V.sum())

class Silverfox:
    """Layers blue, green, red."""
    def __init__(s, pid):
        from reference import Material
        s.F = F = Material(pid, 0, "film"); s.d, s.dmin, s.rev, s.S, s.bal = F.d, F.dmin, F.rev, F.S, F.bal
    def develop(s, light, px=None, grain=False):
        from reference import expose, film_dye
        return film_dye(s.F, expose(s.F, light, s.F.bal), px, grain=1.0 if grain else 0.0, seed=3)
    def from_layers(s, E):
        from reference import film_dye
        return film_dye(s.F, E[None], None)[0]
class Spektrafilm:
    """Layers red, green, blue."""
    def __init__(s, pid, paper="kodak_2383"):
        from spektrafilm import init_params, digest_params, Simulator
        s.make = lambda **k: s._make(init_params, digest_params, Simulator, pid, paper, **k); P = s.make(flat=True); q = P._params.film; s.P = P
        s.d, s.dmin, s.rev = np.nan_to_num(q.data.channel_density).T, np.nan_to_num(q.data.base_density), q.info.type == "positive"; s.S = np.nan_to_num(10.0**q.data.log_sensitivity).T
    def _make(s, init, digest, Sim, pid, paper, flat=False, grain=False, size=1.0):
        p = init(pid, paper); p.io.input_color_space = "ITU-R BT.2020"; p.camera.auto_exposure = False; p.camera.film_format_mm = size; p.debug.deactivate_spatial_effects = flat
        p = digest(p); p.film_render.grain.active = grain; return Sim(p)._pipeline
    def develop(s, light, px=None, grain=False):
        P = s.P if px is None else s.make(grain=grain, size=px*max(light.shape[:2])/1000); a = light if light.ndim == 3 else light[None]; r = P.process(a.copy(), collect="cmy_film"); return r if light.ndim == 3 else r[0]
    def from_layers(s, E): return s.P.process(np.log10(np.maximum(E, 1e-6)/.184)[None], inject="log_e_film", collect="cmy_film")[0]
Engine = {"silverfox": Silverfox, "spektrafilm": Spektrafilm}
def read(e, a, how): D = a@e.d+e.dmin; return visual(D)[..., None] if how == "V" else sheets.density(D, how)

H = np.linspace(-4.5, 4.5, 721)
def ramp(e, how): return read(e, e.develop(.184*10.0**np.repeat(H[:, None], 3, 1)), how)
def align(y, x, want):
    """Exposure axes have no common zero, so the curve may slide along its own."""
    at = lambda t: np.stack([np.interp(x+t, H, q) for q in y.T], 1); t = min(np.arange(-5, 3, .01), key=lambda t: ((at(t)-want)**2).sum()); return t, at(t)
def tones(y, tone): w = np.stack([np.array(tone[c])-tone[c][0] for c in NAMES], 1); _, a = align(y-y.min(0), np.array(tone["logE"]), w); return 100*np.sqrt(np.mean((a-w)**2))/np.ptp(w)
def sensitivity(S, own):
    d = []
    for s, q in zip(S, own.values()): v = np.array(q["log"]); e = np.log10(np.maximum(np.interp(q["nm"], WL, s), 1e-9))-v; k = v > v.max()-1.5; d.append(e[k]-np.median(e[k]))
    return 100*(10**np.sqrt(np.mean(np.concatenate(d)**2))-1)
def dyes(D, own): return 100*np.sqrt(np.mean(np.concatenate([x*(x@v)/(x@x)/v.max()-v/v.max() for d, q in zip(D, own.values()) for v in [np.array(q["density"])] for x in [np.interp(q["nm"], WL, d)]])**2))
def target(m): return (np.array(m["frequency"]), np.array([np.array(m[c])/m[c][0] for c in NAMES]).T, False) if "blue" in m else (np.array(m["frequency"]), np.array(m["visual"])[:, None]/np.mean(m["visual"][:3]), True)
def sharpness(e, m, px=2.0, n=4096):
    f, T, vis = target(m); k = np.round(f*n*px/1000); x = np.arange(n); rng = np.random.default_rng(1); w = np.hanning(n)
    L = 1+.012*sum(np.cos(2*np.pi*j*x/n+rng.uniform(0, 6.28)) for j in k); img = np.repeat((.184*L)[None, :, None], 24, 0)*np.ones(3); y = read(e, e.develop(img, px), "V" if vis else "A" if e.rev else "M")[12]
    amp = np.abs(np.fft.rfft((y-y.mean(0))*w[:, None], axis=0))[k.astype(int)]/np.abs(np.fft.rfft((L-L.mean())*w))[k.astype(int)][:, None]; return 100*np.sqrt(np.mean((amp/(amp[:3].mean(0) if vis else amp[0])-T)**2))
def rms(e, h, how, px=4.0, n=64):
    r = int(48/px); yy, xx = np.mgrid[:r, :r]-(r-1)/2; disk = np.hypot(yy, xx) <= r/2; D = read(e, e.develop(np.full((n*r, n*r, 3), .184*10.0**h), px, True), how)
    T = (10.0**-D).reshape(n, r, n, r, -1).transpose(0, 2, 4, 1, 3)[..., disk].mean(-1); return (-np.log10(T)).reshape(n*n, -1).std(0)
def grain(e, m):
    """Per cent off the published rms. Every exposure for Vision3, otherwise the one published density."""
    if "rms" in m:
        R = m["rms"]; y = ramp(e, "M"); x = np.array(R["logE"], float); w = np.stack([np.array(R["density"][c])-R["density"][c][0] for c in NAMES], 1); t, _ = align(y-y.min(0), x, w); k = np.linspace(0, len(x)-1, 13).astype(int)
        e_ = np.array([np.log(rms(e, x[i]+t, "M")/[R["rms"][c][i] for c in NAMES]) for i in k]); return 100*(np.exp(np.sqrt(np.mean(e_**2)))-1), np.exp(e_.mean())
    y = ramp(e, "V")[:, 0]; at = 1.0+(y.min() if "above" in m["rms_at"] else 0); h = H[np.abs(y-at).argmin()]; q = rms(e, h, "V")[0]/m["rms_visual"]; return 100*(np.exp(abs(np.log(q)))-1), q

def chart(name, path):
    """The real print of US 5,985,529. Both engines get the same light, the same printing condition (Kodak's laboratory aim) and the same viewing."""
    from scipy.optimize import fsolve
    import chart as K; from reference import Material, lab, WD50, adapt, W65, R2020
    q = json.loads(K.SPECTRA.read_text("utf-8"))["patches"]; R = np.array([np.interp(WL, np.arange(380, 731, 10), q[n]) for n in K.NAMES]); e = Engine[name]("kodak_vision3_500t"); out = {}
    rgb = np.maximum(K.from_lab(K.CHART)@(np.linalg.inv(R2020)@adapt(WD50, W65)).T, 0); flare = lambda E: (E+.005)/(1+.005/.184)
    if name == "silverfox":
        from reference import expose, paper_log_exposure, view
        P = Material("kodak_2383", 0, "print"); L = e.bal; E = {"spectra": (R*L)@e.S.T/(e.S@L)*.184, "rgb": expose(e.F, rgb, e.F.bal)}; E["spectra"] = np.maximum((R*L)@e.S.T/(e.S@L), 1e-6)
        pr = lambda a, b: P.neutral(paper_log_exposure(e.F, P, a)+b); d, dmin = P.d, P.dmin; grey = e.from_layers(np.full((1, 3), .184)); aim = (1.03, 1.06, 1.09)
    else:
        from spektrafilm.model.illuminants import standard_illuminant
        p = e.P._params; L = standard_illuminant(p.film.info.reference_illuminant); E = {"spectra": np.maximum((R*L)@e.S.T/(e.S@L), 1e-6), "rgb": .184*10.0**e.P.process(rgb[None], collect="log_e_film")[0]}
        d, dmin = np.nan_to_num(p.print.data.channel_density).T, np.nan_to_num(p.print.data.base_density); grey = e.from_layers(np.full((1, 3), .184)); aim = (1.03, 1.06, 1.09)
        pr = lambda a, b: e.P.process(e.P.process(a[None], inject="cmy_film", collect="log_e_print")+b, inject="log_e_print", collect="cmy_print")[0]
    view_ = lambda a: lab(((10.0**-(a@d+dmin)*ILL["D50"])@CMF)/((10.0**-dmin*ILL["D50"])@CMF)*WD50, WD50); b = fsolve(lambda b: sheets.density(pr(grey, b)@d+dmin, "A")[0]-aim, np.zeros(3)+.01)
    for k, v in E.items(): r = K.compare(view_(pr(e.from_layers(flare(v)), b))); out[k] = {"error": round(r["error"], 1), "hue": round(r["hue"], 1), "chroma": round(r["chroma"], 2)}
    return out

def run(name, path):
    if name == "spektrafilm": sys.path.insert(0, str(Path(path)/"src"))
    out = {}
    for pid in sorted((set(CURVES) | set(C.MEASURED))-{"pgi_at_4.4x"}):
        if "Push" in pid: continue
        try: e = Engine[name](pid)
        except FileNotFoundError: continue
        own, m, r = CURVES.get(pid, {}), C.MEASURED.get(pid, {}), {}; o = slice(None) if name == "silverfox" else slice(None, None, -1)
        if "tone" in own: r["tones"] = tones(ramp(e, "M"), own["tone"])
        if "sensitivity" in own: r["sensitivity"] = sensitivity(e.S[o], own["sensitivity"])
        if "dyes" in own: r["dyes"] = dyes(e.d[o], own["dyes"])
        if "mtf" in m: r["sharpness"] = sharpness(e, m["mtf"])
        if "rms" in m or "rms_visual" in m and pid != "kodak_kodachrome_64": r["grain"], r["grain_ratio"] = grain(e, m)
        out[pid] = {k: round(float(v), 2) for k, v in r.items()}; print(pid, out[pid], flush=True)
    out["chart"] = chart(name, path); print(out["chart"]); return out

FOTU = {"kodak_vision3_500t": "vision500t", "kodak_vision3_250d": "vision250d", "kodak_portra_400": "portra400", "kodak_ektar_100": "ektar100", "kodak_gold_200": "gold200", "kodak_ultramax_400": "ultramax400", "kodak_ektachrome_100": "ektachromee100",
        "fujifilm_provia_100f": "provia100f", "fujifilm_pro_400h": "pro400h", "fujifilm_xtra_400": "superia400", "fujifilm_c200": "c200", "ilford_hp5_plus": "hp5plus400", "ilford_fp4_plus": "fp4plus125", "ilford_delta_3200": "delta3200"}
def fotufilm(path):
    """Tri-X and T-MAX are left out: its curves are for another developer than the ones digitised here. From its film files: curves, sensitivities, dyes, and the sharpness that its blur and layer inhibition give a weak grey pattern."""
    out = {}
    for pid, f in FOTU.items():
        j = json.loads((Path(path)/"Sources/FotufilmCore/Stocks"/f"{f}.json").read_text("utf-8")); own, m, r = CURVES.get(pid, {}), C.MEASURED.get(pid, {}), {}
        y = np.stack([np.interp(H, c["sampled"]["logExposure"], c["sampled"]["density"]) for c in j["curves"]], 1)[:, ::-1]; sp = j["spectral"]; silver = ROOT/f"sources/digitised/{pid}.json"
        if "tone" in own: r["tones"] = tones(y, own["tone"])
        elif silver.exists(): x, d = map(np.array, json.loads(silver.read_text("utf-8"))["Normal"]); w = (d-d.min())[:, None]; _, a = align(y[:, :1]-y.min(), x, w); r["tones"] = 100*np.sqrt(np.mean((a-w)**2))/np.ptp(w)
        if "sensitivity" in own: r["sensitivity"] = sensitivity(np.array(sp["layerSensitivity"])[::-1], own["sensitivity"])
        if "dyes" in own and "imageDyeDensity" in sp: r["dyes"] = dyes(np.array(sp["imageDyeDensity"])[::-1], own["dyes"])
        if "mtf" in m:
            fr, T, vis = target(m["mtf"]); G = lambda s: np.exp(-2*np.pi**2*(np.asarray(s)[:, None]*fr)**2); w = np.array(j.get("emulsionDiffusionPrimaryShare", [1]*3))[:, None]; S = w*G(j["emulsionDiffusionMM"])+(1-w)*G(j.get("emulsionDiffusionSecondaryMM", [0]*3))
            a = (y[:, ::-1]-y.min(0)[::-1])/np.ptp(y, 0)[::-1]; a = 1-a if y[0, 0] > y[-1, 0] else a; ka, ga = (np.array(j.get(k, [1]*3)) for k in ("couplerReleaseKappa", "couplerReleaseGamma")); rel = a**ga/(a**ga+ka*(1-a)**ga+1e-12)
            mid = np.abs(y[:, 1]-(y[:, 1].min()+.6)).argmin(); g = (rel[mid+24]-rel[mid-24])/(H[mid+24]-H[mid-24]); Kg = np.array(j["couplerInhibition"])*g; c = G([j["couplerDiffusionMM"]])
            out_ = lambda K: (S-c*(K@S))/(1-K.sum(1))[:, None]; both = {}
            for n, K in (("blur alone", Kg*0), ("with inhibition", Kg)): q = out_(K)[::-1].T; q = q/q[0]; q = q.mean(1, keepdims=True) if vis else q; both[n] = 100*np.sqrt(np.mean((q-T)**2))
            r["sharpness"] = min(both.values())         # the engine's exact mix cannot be run here, so it gets the better reading
        out[pid] = {k: round(float(v), 2) for k, v in r.items()}; print(pid, out[pid], flush=True)
    return out

if __name__ == "__main__":
    name, path = sys.argv[1], (sys.argv[2:]+[None])[0]; r = fotufilm(path) if name == "fotufilm" else run(name, path)
    f = ROOT/"sources/digitised/engine_comparison.json"; o = json.loads(f.read_text("utf-8")) if f.exists() else {}; o[name] = r; f.write_text(json.dumps(o, indent=1), encoding="utf-8")
