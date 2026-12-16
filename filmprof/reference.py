"""Slow reference of the whole simulation (spec section 4) in numpy. The Rust engine is tested against its numbers.

  python reference.py render PHOTO.jpg OUT.jpg FILM [PRINT] [--ev 0] [--width 1200] ...
  python reference.py vectors          writes core/tests/reference.json
"""
import argparse, functools, json, pathlib, sys
import numpy as np
from scipy.ndimage import gaussian_filter
from scipy.special import ndtr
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
    def __init__(s, pid, dev=0, kind=None):
        f = next(p for p in (ROOT/"profiles"/k/f"{pid}.json" for k in (kind and [kind] or ["film", "print"])) if p.exists()); s.p = p = json.loads(f.read_text("utf-8"))
        s.S = np.array([10.0**np.array(l["log_sensitivity"]) for l in p["layers"]]); s.d = np.array([l["dye"] for l in p["layers"]]); s.dmin = np.array(p["dmin"])
        d = next((v for v in p["developments"] if v["name"] == dev), None) if isinstance(dev, str) else p["developments"][dev]
        s.sub = [np.array([[q["amount"], q["center"], q["width"], q.get("grains_per_um2", 1)] for q in l["sublayers"]]) for l in d["layers"]]
        s.n = len(s.sub); s.rev = p["polarity"] == "reversal"; s.amax = np.array([q[:, 0].sum() for q in s.sub]); s.M = np.array(p["coupling"]["matrix"])
        iso = d.get("ei") or p.get("iso"); s.h0 = np.log10(p["h_mid"] if p["h_mid"] else 10/iso); s.bal = ILL[p["balance_illuminant"]]
        s.hh = np.arange(-6, 5.001, .01)+s.h0; s.P = np.stack([s.dev(i, s.hh).sum(-1) for i in range(s.n)], 1)
    def dev(s, i, h): q = s.sub[i]; return q[:, 0]*ndtr((np.asarray(h)[..., None]-q[:, 1])/q[:, 2])
    def neutral(s, h): return np.stack([np.interp(h[..., i], s.hh, s.P[:, i]) for i in range(s.n)], -1)
    def dye(s, p): return s.amax-p if s.rev else p
    def density(s, a): return s.dmin+a@s.d

def mirror_blur(a, sig): return a if sig < .3 else gaussian_filter(a, sig, mode="reflect", truncate=5)
def halation_kernel(t, n):
    """Spec 4.3 ring kernel as three non-negative Gaussians, fitted on enclosed energy. Returns [(weight, sigma um)]."""
    from scipy.optimize import nnls
    x = np.linspace(0, 12, 4801)[1:]; th = np.arctan(x); s1 = n*np.sin(th)
    c1, c2 = np.cos(th), np.sqrt(np.maximum(0, 1-s1**2)); rs, rp = ((n*c1-c2)/(n*c1+c2))**2, ((c1-n*c2)/(c1+n*c2))**2
    R = np.where(s1 >= 1, 1, (rs+rp)/2); e = np.cumsum(R*(1+x*x)**-2*x); e /= e[-1]
    sg = np.array([.45, .9, 2.0]); G = 1-np.exp(-x[:, None]**2/(2*sg**2)); w, _ = nnls(np.r_[G, 1e3*np.ones((1, 3))], np.r_[e, 1e3])
    return [(a/w.sum(), g*2*t) for a, g in zip(w, sg)]

def expose(F, rgb, light=None, filt=None):
    """Scene RGB to log exposure per layer, without blur. Filters are exposure-compensated."""
    f = np.ones(81) if filt is None else filt; E = lookup_a(table_a(F.S, F.bal, light, f), rgb)
    if filt is not None: E = E/np.exp(np.log((F.S@(F.bal*f))/(F.S@F.bal)).mean())
    return np.maximum(E, 1e-6)

def film_dye(F, E, px=None, ev=0.0, grain=1.0, halo=1.0, inter=1.0, seed=1):
    """Layer exposures (h,w,n) to dye amounts; px = pixel pitch in um, None = no spatial effects."""
    L = F.p["layers"]
    if px:
        ker = halation_kernel(F.p["base"]["thickness_um"], F.p["base"]["index"]); out = []
        for i in range(F.n):
            e = E[..., i]; a = L[i]["scatter"]["amount"]; e = (1-a)*e+a*mirror_blur(e, L[i]["scatter"]["sigma_um"]/px); q = L[i]["halation"]*halo
            out.append((e+q*sum(w*mirror_blur(e, s/px) for w, s in ker))/(1+q) if q else e)
        E = np.stack(out, -1)
    h = np.log10(np.maximum(E, 1e-6)/MID)+F.h0+.30103*ev; p0 = F.neutral(h); M = F.M*inter
    inh = np.stack([mirror_blur(p0[..., i], F.p["coupling"]["sigma_um"]/px) for i in range(F.n)], -1) if px else p0
    hp = h-inh@M.T; p = np.zeros_like(hp); rng = np.random.default_rng(seed)
    for i in range(F.n):
        x = F.hh-F.P@M[i]; assert (np.diff(x) > 0).all(), "interaction too strong"; hn = np.interp(hp[..., i], x, F.hh); pk = F.dev(i, hn); p[..., i] = pk.sum(-1)
        if px and grain:
            q = F.sub[i]; u = F.p["grain"]["uniformity"]; f = pk/q[:, 0]; v = (q[:, 0]**2*f*(1-u*f)/(q[:, 3]*px*px)).sum(-1)
            z = mirror_blur(rng.standard_normal(v.shape), F.p["grain"]["cloud_um"]/px); p[..., i] = np.clip(p[..., i]+grain*np.sqrt(v)*z, 0, F.amax[i])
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
Y50 = ((50+16)/116)**3
def balance_from(F, K, reference, exposed):
    """Per-layer log offsets that print the reference grey card as neutral L* 50, then one common offset for the exposed card."""
    def common(b):
        lo, hi = -8.0, 8.0
        for _ in range(60):
            t = (lo+hi)/2; Y = view(K, K.neutral(b+t))[1]; lo, hi = (t, hi) if Y > Y50 else (lo, t)
        return (lo+hi)/2
    base = paper_log_exposure(F, K, reference); s = np.full(K.n, common(base)); goal = Y50*WD50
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
    ker = [{"base": b, "gaussians": halation_kernel(*b)} for b in ((100, 1.65), (125, 1.48))]
    (ROOT/"core/tests/reference.json").write_text(json.dumps({"rgb": rgb.tolist(), "cases": out, "halation": ker}), encoding="utf-8")

if __name__ == "__main__":
    from PIL import Image
    ap = argparse.ArgumentParser(); ap.add_argument("cmd"); ap.add_argument("args", nargs="*"); ap.add_argument("--ev", type=float, default=0); ap.add_argument("--width", type=int, default=1200)
    o = ap.parse_args()
    if o.cmd == "vectors": vectors()
    if o.cmd == "render": Image.fromarray(render(load_photo(o.args[0], o.width), *o.args[2:4], ev=o.ev)).save(o.args[1], quality=93)
