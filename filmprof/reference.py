"""Slow reference of the whole simulation (spec section 4) in numpy. The Rust engine is tested against its numbers.

  python reference.py render PHOTO.jpg OUT.jpg FILM [PRINT] [--ev 0] [--width 1200] ...
  python reference.py vectors          writes core/tests/reference.json
"""
import argparse, functools, json, pathlib, sys
import numpy as np
from scipy.ndimage import gaussian_filter
from scipy.special import erf, ndtr
from common import ROOT, WL

SP = np.loadtxt(ROOT/"core/data/spectra.csv", delimiter=","); CMF = SP[:, 1:4]
ILL = {"D50": SP[:, 4], "D55": SP[:, 5], "D65": SP[:, 6]}
planck = lambda T: (lambda l: l**-5/np.expm1(1.4387769e7/(l*T)))(WL.astype(float))
ILL["3200K"] = planck(3200)/planck(3200)[36]*100
white = lambda L: CMF.T@L/(CMF[:, 1]@L)
BRAD = np.array([[.8951, .2664, -.1614], [-.7502, 1.7135, .0367], [.0389, -.0685, 1.0296]])
def adapt(a, b): A, B = BRAD@a, BRAD@b; return np.linalg.inv(BRAD)@np.diag(B/A)@BRAD
def rgb2xyz(p, w):
    M = np.array([[x/y, 1, (1-x-y)/y] for x, y in p]).T; return M*np.linalg.solve(M, w)
W65 = np.array([.95047, 1, 1.08883])
R2020 = rgb2xyz(((.708, .292), (.170, .797), (.131, .046)), W65)
SRGB = rgb2xyz(((.64, .33), (.30, .60), (.15, .06)), W65)
WD50, WD55 = white(ILL["D50"]), white(ILL["D55"])
R2020_55 = adapt(W65, WD55)@R2020
MID = 0.184

def lab(xyz, w):
    t = xyz/w; f = np.where(t > 216/24389, np.cbrt(t), (24389/27*t+16)/116)
    return np.stack([116*f[..., 1]-16, 500*(f[..., 0]-f[..., 1]), 200*(f[..., 1]-f[..., 2])], -1)

# ---- RGB to reflectance: smooth sigmoid spectra (Jakob and Hanika 2019, own solver)
T = (WL-380)/400.0; BASIS = np.stack([T*T, T, np.ones_like(T)], 1)
OBS = CMF*ILL["D55"][:, None]/(CMF[:, 1]@ILL["D55"])
def solve(targets):
    """targets (n,3) XYZ under D55 -> coefficients (n,3), damped Gauss-Newton in Lab."""
    n = len(targets); goal = lab(targets, WD55); c = np.zeros((n, 3)); mu = np.full(n, 1e-2)
    y = np.clip(targets[:, 1], .01, .99)-.5; c[:, 2] = y/np.sqrt(.25-y*y)
    def ev(c):
        x = c@BASIS.T; s = .5+.5*x/np.sqrt(1+x*x); return x, s, lab(s@OBS, WD55)
    x, s, L = ev(c); err = ((L-goal)**2).sum(1)
    for _ in range(60):
        ds = .5*(1+x*x)**-1.5; X = s@OBS
        dX = np.einsum("nl,lk,lj->njk", ds, BASIS, OBS); t = X/WD55
        df = np.where(t > 216/24389, np.cbrt(np.maximum(t, 1e-9))**-2/3, 24389/27/116)/WD55; F = df[..., None]*dX
        J = np.stack([116*F[:, 1], 500*(F[:, 0]-F[:, 1]), 200*(F[:, 1]-F[:, 2])], 1); r = L-goal
        H = np.einsum("nji,njk->nik", J, J); d = np.einsum("nii->ni", H)+1e-6
        step = np.linalg.solve(H+(mu[:, None]*d)[..., None]*np.eye(3), np.einsum("nji,nj->ni", J, r)[..., None])[..., 0]
        c2 = np.clip(c-step, -2000, 2000); x2, s2, L2 = ev(c2); e2 = ((L2-goal)**2).sum(1); ok = e2 < err
        c[ok], x[ok], s[ok], L[ok], err[ok] = c2[ok], x2[ok], s2[ok], L2[ok], e2[ok]; mu = np.where(ok, mu/4, mu*4).clip(1e-9, 1e9)
    return c, np.sqrt(err)
N = 64
@functools.lru_cache(1)
def spectra_table():
    """(3, N, N, 81): reflectance for colours whose largest channel m is 0.5; the two others run 0..m."""
    g = np.linspace(0, 1, N); a, b = np.meshgrid(g, g, indexing="ij"); out, errs = [], []
    for m in range(3):
        rgb = np.ones((N, N, 3)); rgb[..., (m+1) % 3], rgb[..., (m+2) % 3] = a, b
        c, e = solve((rgb.reshape(-1, 3)*.5)@R2020_55.T); x = c@BASIS.T
        out.append((.5+.5*x/np.sqrt(1+x*x)).reshape(N, N, 81)); errs.append(e.reshape(N, N))
    return np.array(out), np.array(errs)
def table_a(S, Lbal, light=None, filt=1.0):
    L = ILL["D55"] if light is None else light
    s, _ = spectra_table(); return (s*(L*filt))@S.T*2/(S@Lbal)
def lookup_a(tab, rgb):
    m = rgb.max(-1); k = rgb.argmax(-1); mm = np.maximum(m, 1e-9)
    u = np.take_along_axis(rgb, ((k+1) % 3)[..., None], -1)[..., 0]/mm*(N-1); v = np.take_along_axis(rgb, ((k+2) % 3)[..., None], -1)[..., 0]/mm*(N-1)
    i, j = np.minimum(u.astype(int), N-2), np.minimum(v.astype(int), N-2); fu, fv = (u-i)[..., None], (v-j)[..., None]
    return m[..., None]*((tab[k, i, j]*(1-fv)+tab[k, i, j+1]*fv)*(1-fu)+(tab[k, i+1, j]*(1-fv)+tab[k, i+1, j+1]*fv)*fu)

# ---- materials
class Material:
    def __init__(s, pid, dev=0, kind=None, chem=None):
        """chem: how the film was developed, as keyword arguments of chemistry.process()."""
        f = next(p for p in (ROOT/"profiles"/k/f"{pid}.json" for k in (kind and [kind] or ["film", "print"])) if p.exists()); s.p = p = json.loads(f.read_text("utf-8"))
        s.S = np.array([10.0**np.array(l["log_sensitivity"]) for l in p["layers"]]); s.d = np.array([l["dye"] for l in p["layers"]]); s.dmin = np.array(p["dmin"])
        d = next((v for v in p["developments"] if v["name"] == dev), None) if isinstance(dev, str) else p["developments"][dev]
        if chem: from chemistry import process; d = process(p, **chem)
        s.done = d["layers"]; s.sub = [np.array([[q["amount"], q["center"], q["width"], q.get("grains_per_um2", 1)] for q in l["sublayers"]]) for l in d["layers"]]
        s.c = [max(l.get("exhaustion", 0), 1e-3) for l in d["layers"]]; s.fog = [l.get("fog", 0) for l in d["layers"]]; s.trim = [l.get("grain_trim") for l in d["layers"]]; s.spread = p["coupling"].get("spread", 1.0)
        s.n = len(s.sub); s.rev = p["polarity"] == "reversal"; s.amax = np.array([q[:, 0].sum() for q in s.sub]); s.M = np.array(p["coupling"]["matrix"])
        iso = d.get("ei") or p.get("iso"); s.h0 = np.log10(p["h_mid"] if p["h_mid"] else 10/iso); s.bal = ILL[p["balance_illuminant"]]
        s.hh = np.arange(-6, 5.001, .01)+s.h0; s.P = np.stack([s.dev(i, s.hh).sum(-1) for i in range(s.n)], 1)
        if chem: s.M = s.M*min(1, .9/max((np.gradient(s.P, s.hh, axis=0)@s.M.T).max(), 1e-9))      # overdeveloped film can ask for more layer interaction than the curves allow
    def dev(s, i, h): q = s.sub[i]; return q[:, 0]*ndtr((np.asarray(h)[..., None]-q[:, 1])/q[:, 2])
    def grain_var(s, i, f, h):
        """Dye variance times area (um2) at log exposures h, where light has developed the shares f of each sublayer. The physics is in filmprof/crystals.py, noise().
        Films whose grain is published at every exposure carry a factor that brings the formula onto the published curve."""
        q, c = s.sub[i], s.c[i]; f = 1-f if s.rev else f               # slide film: the dye comes from the crystals the light left alone
        k = -np.expm1(-c); base = -np.expm1(-c*s.fog[i])/k; left = 1-(base+(1-base)*f)*k
        v = ((q[:, 0]/(1-base)*c/k*left)**2*(-np.log(left)/c)/q[:, 3]).sum(-1); return v*np.interp(np.asarray(h)-s.h0, np.linspace(-3, 3, 61), s.trim[i]) if s.trim[i] else v
    def neutral(s, h): return np.stack([np.interp(h[..., i], s.hh, s.P[:, i]) for i in range(s.n)], -1)
    def dye(s, p): return s.amax-p if s.rev else p
    def neutral_held(s, light):
        """Development of each layer in a flat area with these layer exposures (grey card = .184), layer interaction included."""
        h = np.log10(np.maximum(light, 1e-6)/MID)+s.h0; hp = h-s.M@s.neutral(h); return s.neutral(np.array([np.interp(hp[i], s.hh-s.P@s.M[i], s.hh) for i in range(s.n)]))
    def density(s, a): return s.dmin+a@s.d

def mirror_blur(a, sig): return a if sig < .3 else gaussian_filter(a, sig, mode="reflect", truncate=5)
EMULSION, PLATE = .35, .05                # [inferred] diffuse reflection of the undeveloped emulsion seen from the base, and of the camera's black pressure plate
def back(t, index, density, backing="air"):
    """Share of light at angle t in the base that returns: Fresnel reflection at the base-air surface, total beyond about 42 degrees, plus a little from the
    pressure plate behind it, dimmed twice by whatever absorbs between emulsion and base. A rem-jet backing leaves 1 % at any angle."""
    if backing == "remjet": return np.full_like(t, .01)
    s = index*np.sin(t); c1, c2 = np.cos(t), np.sqrt(np.maximum(0, 1-s*s)); R = np.where(s >= 1, 1, (((index*c1-c2)/(index*c1+c2))**2+((c1-index*c2)/(c1+index*c2))**2)/2)
    return (R+(1-R)**2*PLATE/(1-PLATE*R))*10**(-2*density/np.maximum(c1, 1e-6))
@functools.lru_cache(8)
def halo_transform(px, shape, thickness, index, backing, density):
    """Fourier transform of the halo of one point of light: where light returns to after leaving the emulsion in all directions, crossing the base
    and reflecting, again and again. One bounce at angle t lands 2 x thickness x tan t away, so a bare base gives a dark disc inside a bright ring."""
    T = 2*thickness; h, w = shape; yy, xx = np.fft.fftfreq(h, 1/h)[:, None]*px, np.fft.fftfreq(w, 1/w)[None]*px; k = 0
    for a in (-1/3, 0, 1/3):
        for b in (-1/3, 0, 1/3): x2 = ((yy+a*px)**2+(xx+b*px)**2)/T**2; k = k+back(np.arctan(np.sqrt(x2)), index, density, backing)/(np.pi*T**2*(1+x2)**2)
    f = np.fft.rfft2(k*px*px/9); f = f/(1-EMULSION*f); return f/f[0, 0].real
def scatter_transform(px, shape, cycles, mtf, cloud=0.0):
    """How the emulsion passes each spatial frequency: its measured MTF, continued past the last point at the same rate. cloud: blur (um) added later by dye clouds that are simulated one by one."""
    h, w = shape; f = np.hypot(np.fft.fftfreq(h, px)[:, None], np.arange(w//2+1)[None]/(w*px))*1000; c, m = np.r_[0, cycles], np.r_[1, mtf]
    if cloud: m = np.minimum(m/np.exp(-2*np.pi**2*(cloud*1e-3*c)**2), 1)
    fall = max(np.log(max(m[-4], 1e-6)/max(m[-1], 1e-6))/(c[-1]-c[-4]), 1e-3); y = np.where(f < c[1], 1-(1-m[1])*(f/c[1])**2, np.interp(f, c, m))      # below the first measurement like any smooth blur; a straight line there would veil the whole picture
    return np.where(f <= c[-1], y, m[-1]*np.exp(-fall*(f-c[-1])))
def halo_light(e, px, base, density, q=None, cycles=None, mtf=None, cloud=0.0):
    """One layer's light after scatter in the emulsion and halation, total light unchanged. q: halation strength; None gives the halo alone. The picture's edge is mirrored."""
    from scipy.fft import next_fast_len
    m = int(min(8*2*base["thickness_um"]/px, 2000)); pad = [(m, next_fast_len(n+2*m)-n-m) for n in e.shape]; E = np.pad(e, pad, mode="symmetric"); H = 1.0
    if q is None or q: H = halo_transform(px, E.shape, base["thickness_um"], base["index"], base.get("backing", "air"), density)
    if q is not None: H = (1+q*H)/(1+q)
    if mtf is not None: H = H*scatter_transform(px, E.shape, cycles, mtf, cloud)
    return np.maximum(np.fft.irfft2(np.fft.rfft2(E)*H, E.shape)[m:m+e.shape[0], m:m+e.shape[1]], 0)

def expose(F, rgb, light=None, filt=None):
    """Scene RGB to log exposure per layer, without blur. Filters are exposure-compensated."""
    f = np.ones(81) if filt is None else filt; E = lookup_a(table_a(F.S, F.bal, light, f), rgb)
    if filt is not None: E = E/((F.S@(F.bal*f))/(F.S@F.bal)).mean()
    return np.maximum(E, 1e-6)

def latent(F, E, px=None, ev=0.0, halo=1.0, inter=1.0, cloud=None):
    """Layer exposures (h,w,n) to the log exposure each layer effectively develops at: scatter, halation, layer interaction. px = pixel pitch in um, None = no spatial effects."""
    L = F.p["layers"]
    if px:
        out = [halo_light(E[..., i], px, F.p["base"], L[i].get("back_density", 0), L[i]["halation"]*halo, F.p["mtf_cycles"], L[i]["mtf"], cloud[i] if cloud else 0.0) for i in range(F.n)]
        E = np.stack(out, -1)
    h = np.log10(np.maximum(E, 1e-6)/MID)+F.h0+.30103*ev; p0 = F.neutral(h); M = F.M*inter
    inh = np.stack([mirror_blur(p0[..., i], F.p["coupling"]["sigma_um"]/px) for i in range(F.n)], -1) if px else p0; inh = F.spread*inh+(1-F.spread)*p0
    hp = h-inh@M.T
    for i in range(F.n):
        x = F.hh-F.P@M[i]; assert (np.diff(x) > 0).all(), "interaction too strong"; hp[..., i] = np.interp(hp[..., i], x, F.hh)
    return hp

DIFFUSION = 1.0         # um, how far oxidised developer travels [inferred: the published MTF curves leave room for about this much]
COATS = (1.8, 0.8)      # um: crystals above the first are the fast coat, below the second the slow one. The patent films are built this way
def cloud_um(F, i):
    """Mean width of the dye clouds of layer i."""
    q, d = (np.array([u[k] for u in F.done[i]["sublayers"]]) for k in ("amount", "diameter_um")); far = DIFFUSION if F.n == 3 or F.p["process"] == "C-41" else 0; v = 0
    for lo, hi in ((COATS[0], 99), (COATS[1], COATS[0]), (0, COATS[1])) if F.n == 3 else ((0, 99),):
        k = (d > lo) & (d <= hi); v += q[k].sum()*((np.average(d[k], weights=q[k])/4)**2+far**2) if k.any() else 0
    return np.sqrt(v/q.sum())
def grain_spread(px, cloud):
    """Blur, in pixels, that gives white noise the grain's strength in pixels of px um: each averages over dye clouds, and neighbours share clouds. Over larger areas the strength stays the published one."""
    r = cloud/px; left = erf(.5/r)-2*r/np.sqrt(np.pi)*-np.expm1(-.25/r**2); wide = .5/(np.sqrt(np.pi)*left); k = np.arange(1, 11)
    if wide > 2: return wide
    lo, hi = .1, 2.5
    for _ in range(30): b = (lo+hi)/2; w = np.exp(-.5*(k/b)**2); lo, hi = (b, hi) if (1+2*(w*w).sum())/(1+2*w.sum())**2 > left else (lo, b)
    return (lo+hi)/2

def film_dye(F, E, px=None, ev=0.0, grain=1.0, halo=1.0, inter=1.0, seed=1):
    """Layer exposures (h,w,n) to dye amounts, with grain from the statistics of the crystals. develop.py places the crystals themselves."""
    hn = latent(F, E, px, ev, halo, inter); p = np.zeros_like(hn); rng = np.random.default_rng(seed)
    for i in range(F.n):
        pk = F.dev(i, hn[..., i]); p[..., i] = pk.sum(-1)
        if px and grain:
            q = F.sub[i]; v = F.grain_var(i, pk/q[:, 0], hn[..., i])/(px*px)
            z = gaussian_filter(rng.standard_normal(v.shape), grain_spread(px, cloud_um(F, i)), mode="reflect", truncate=5); p[..., i] += grain*np.sqrt(v)*z          # not limited to 0: clear film has its own fog, which varies both ways
    return F.dye(p)

# ---- printing
def soft(a, b, w=10.0): s = lambda x: 1/(1+np.exp(-x/(w/4))); return s(WL-a)*s(b-WL)
def lamp(y, m): return planck(3200)/planck(3200)[36]*10**(-(y*soft(400, 500)+m*soft(500, 600))/100)
def paper_log_exposure(F, K, a, y=0.0, m=0.0):
    """Log paper exposure relative to the film's mid grey under the standard 55Y 65M pack."""
    T = lambda D: 10.0**-D; ref = (lamp(55, 65)*T(F.density(mid_dye(F))))@K.S.T
    return np.log10(np.maximum((lamp(55+y, 65+m)*T(F.density(a)))@K.S.T, 1e-30)/ref)
DAYLIGHT = np.ones(3)                     # scene colour of a grey card in D55
def mid_dye(F, ev=0.0, neutral=None, inter=1.0):
    """Dyes of an 18.4% grey card. neutral = scene RGB of the light the print is balanced for; None = the film's own light."""
    if neutral is None: return F.dye(F.neutral(np.full(F.n, F.h0+.30103*ev)))
    return film_dye(F, expose(F, MID*np.asarray(neutral, float)[None]), None, ev, inter=inter)[0]
def view(K, a, glare=None):
    """Dye amounts to XYZ relative to the material's own white under D50."""
    g = (.005 if K.p["view"] == "reflection" else 0.0) if glare is None else glare; L = ILL["D50"]
    w = (10.0**-K.dmin*L)@CMF; X = (10.0**-K.density(a)*L)@CMF; return (X/w*(1-g)+g)*WD50
Y50 = ((50+16)/116)**3                    # a grey card printed at L* 50
def grey(K): return K.p.get("grey_card", Y50)
def balance_from(F, K, reference, exposed):
    """Per-layer log offsets that print the reference grey card as neutral grey (L* 50, or the print film's laboratory aim density), then one common offset for the exposed card."""
    def common(b):
        lo, hi = -8.0, 8.0
        for _ in range(60):
            t = (lo+hi)/2; Y = view(K, K.neutral(b+t))[1]; lo, hi = (t, hi) if Y > grey(K) else (lo, t)
        return (lo+hi)/2
    base = paper_log_exposure(F, K, reference); s = np.full(K.n, common(base)); goal = grey(K)*WD50
    f = lambda s: lab(view(K, K.neutral(base+s)), WD50)-lab(goal, WD50)
    for _ in range(40 if K.n == 3 else 0):
        r = f(s); J = np.stack([(f(s+1e-3*np.eye(3)[i])-r)/1e-3 for i in range(3)], 1); st = np.linalg.solve(J, r)
        s = s-np.clip(st, -.2, .2)
        if np.abs(st).max() < 1e-7: break
    return s+common(paper_log_exposure(F, K, exposed)+s)
def balance(F, K, ev=0.0, neutral=None, inter=1.0):
    return balance_from(F, K, mid_dye(F, 0, neutral, inter), mid_dye(F, ev, neutral, inter))
def output(X):
    """XYZ (D50) to display sRGB: adapt, pull out-of-gamut chroma in at constant Oklab lightness, encode."""
    lin = X@(np.linalg.inv(SRGB)@adapt(WD50, W65)).T
    M1 = np.array([[.4122214708, .5363325363, .0514459929], [.2119034982, .6806995451, .1073969566], [.0883024619, .2817188376, .6299787005]])
    M2 = np.array([[.2104542553, .7936177850, -.0040720468], [1.9779984951, -2.4285922050, .4505937099], [.0259040371, .7827717662, -.8086757660]])
    lm = np.cbrt(lin@M1.T)@M2.T; lo, hi = np.zeros(lin.shape[:-1]), np.ones(lin.shape[:-1]); i1, i2 = np.linalg.inv(M1), np.linalg.inv(M2)
    L = np.clip(lm[..., :1], 0, 1); back = lambda k: ((np.concatenate([L, lm[..., 1:]*k[..., None]], -1)@i2.T)**3)@i1.T
    inside = lambda r: ((r > -1e-4) & (r < 1.0001)).all(-1); full = inside(back(hi))
    for _ in range(16): md = (lo+hi)/2; ok = inside(back(md)); lo, hi = np.where(ok, md, lo), np.where(ok, hi, md)
    r = np.clip(back(np.where(full, 1, lo)), 0, 1); return np.where(r <= .0031308, 12.92*r, 1.055*r**(1/2.4)-.055)

def finish(F, K, a, ev=0.0, auto=True, bright=0.0, y=0.0, m=0.0, neutral=DAYLIGHT, inter=1.0):
    if K is None: return view(F, a)
    s = balance(F, K, ev if auto else 0.0, neutral, inter); return view(K, K.neutral(paper_log_exposure(F, K, a, y, m)+s-.30103*bright))

def load_photo(path, width, recover=1.0):
    from PIL import Image, ImageOps
    im = ImageOps.exif_transpose(Image.open(path)).convert("RGB"); k = width/max(im.size); im = im.resize((round(im.width*k), round(im.height*k)), Image.BOX)
    v = np.asarray(im)/255.0; lin = np.where(v <= .04045, v/12.92, ((v+.055)/1.055)**2.4); m = np.clip((lin.max(-1, keepdims=True)-.6)/.4, 0, 1)
    return np.maximum(lin@(np.linalg.inv(R2020)@SRGB).T, 0)*(1+(2**recover-1)*(m*m*(3-2*m))**2)

def render(photo, film, paper=None, dev=0, grade=0, ev=0.0, frame=36.0, **kw):
    """photo: linear Rec.2020 array. paper None = the film's default, "" = view directly."""
    F = Material(film, dev, "film"); pid = F.p["default_print"] if paper is None else paper; K = Material(pid, grade, "print") if pid else None
    fin = {k: kw.pop(k) for k in ("auto", "bright", "y", "m", "neutral") if k in kw}; px = frame*1000/max(photo.shape[:2])
    a = film_dye(F, expose(F, photo), px, ev, **kw); out = np.concatenate([output(finish(F, K, r, ev, inter=kw.get('inter', 1.0), **fin)) for r in np.array_split(a, 24)])
    return (out*255+.5).astype(np.uint8)

def vectors():
    """Numbers the Rust engine must reproduce: no blur, no grain."""
    rgb = np.array([[.184]*3, [.02]*3, [.9]*3, [.35, .2, .13], [.1, .17, .34], [.06, .12, .04], [.5, .05, .04], [.7, .5, .05], [.03, .05, .2], [2.5, 2.2, 1.6]])
    cases = [("kodak_portra_400", "kodak_portra_endura", 0.0), ("kodak_portra_400", "generic_lab_scan", 2.0), ("kodak_gold_200", "generic_lab_scan", 0.0), ("kodak_vision3_500t", "kodak_2383", 0.0),
             ("fujifilm_velvia_100", None, 0.0), ("kodak_kodachrome_64", None, -0.5), ("kodak_tri_x_400", "ilford_multigrade_iv_rc", 0.0), ("ilford_xp2_super", "ilford_multigrade_iv_rc", 1.0)]
    out = []
    for f, k, ev in cases:
        F, K = Material(f, 0, "film"), Material(k, 0, "print") if k else None; E = expose(F, rgb); a = film_dye(F, E, None, ev)
        out.append({"film": f, "print": k, "ev": ev, "exposure": E.round(6).tolist(), "dye": a.round(6).tolist(), "screen": output(finish(F, K, a, ev)).round(5).tolist()})
    n = 121; dot = np.zeros((n, n)); dot[n//2, n//2] = 1.0; rings = []
    P = Material("kodak_portra_400", 0, "film").p; own = (P["mtf_cycles"], P["layers"][2]["mtf"])
    for t, index, backing, density, px, q, sharp, cloud in ((125, 1.48, "air", 0.0, 20.0, None, None, 0.0), (100, 1.65, "air", 0.16, 20.0, None, None, 0.0), (125, 1.48, "remjet", 0.0, 20.0, None, None, 0.0), (125, 1.48, "air", 0.2, 4.0, .13, own, 0.0), (125, 1.48, "air", 0.2, 2.0, 0.0, own, 1.2)):
        base = {"thickness_um": t, "index": index, "backing": backing}; c, m = sharp or (None, None)
        rings.append({"base": base, "density": density, "px": px, "n": n, "halation": q, "cycles": c or [], "mtf": m or [], "cloud": cloud, "row": halo_light(dot, px, base, density, q, c, m, cloud)[n//2, n//2:].tolist()})
    labs = []; h = np.linspace(-2, 2, 17)
    for f, c in (("kodak_portra_400", {"minutes": 4.2}), ("kodak_vision3_200t", {"celsius": 43.3}), ("kodak_tri_x_400", {"bath": 1, "minutes": 5., "celsius": 24., "agitation": "gentle"}), ("kodak_ektachrome_100", {"minutes": 8.}), ("ilford_hp5_plus", {"bath": 1, "minutes": 12.5, "agitation": "continuous"})):
        F = Material(f, 0, "film", c); labs.append({"film": f, "bath": 0, "minutes": None, "celsius": None, "agitation": "normal", **c, "h": h.tolist(), "dye": F.dye(F.neutral(np.stack([h+F.h0]*F.n, 1))).round(5).tolist(), "fog": [round(float(v), 5) for v in F.fog], "exhaustion": [round(float(v), 5) for v in F.c]})
    (ROOT/"core/tests/reference.json").write_text(json.dumps({"rgb": rgb.tolist(), "cases": out, "halation": rings, "lab": labs}), encoding="utf-8")

if __name__ == "__main__":
    from PIL import Image
    ap = argparse.ArgumentParser(); ap.add_argument("cmd"); ap.add_argument("args", nargs="*"); ap.add_argument("--ev", type=float, default=0); ap.add_argument("--width", type=int, default=1200); ap.add_argument("--recover", type=float, default=1, help="stops added to blown-out lights")
    o = ap.parse_args()
    if o.cmd == "vectors": vectors()
    if o.cmd == "render": Image.fromarray(render(load_photo(o.args[0], o.width, o.recover), *o.args[2:4], ev=o.ev)).save(o.args[1], quality=93)
