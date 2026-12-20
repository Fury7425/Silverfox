"""Develop a whole photo crystal by crystal, then print it by shining light through the dye clouds. Takes minutes.

  python develop.py PHOTO FILM OUT.jpg [PRINT] [--ev 0] [--recover 1] [--cell 1] [--pixel 4] [--area X Y W H]   area in mm of a 36 mm frame
  python develop.py check [FILM ...]        simulated curve and grain against the published ones

How each 1 um cell of film is made:
 1. The photo's light reaches each layer through scatter, halation and layer interaction (reference.latent).
 2. Every emulsion of every layer has its own crystals there. Each crystal absorbs photons at random and develops, or not, with the
    chance that crystals.developed() gives its size. Developed crystals of a random coating follow a Poisson distribution, so drawing
    that number per cell gives the same film as asking each crystal in turn.
 3. Oxidised developer spreads from each developed crystal and turns coupler into dye. Crystals close together compete for the same
    coupler, so clouds merge instead of adding up.
 4. Light passes through the three layers' clouds cell by cell. The paper, or the eye for slides, gets the average light, not the average density.
"""
import argparse, concurrent.futures as cf, sys, time
import numpy as np
from scipy.ndimage import gaussian_filter
from scipy.special import exp1
from reference import *

ein = lambda b: np.where(b < 1e-6, b, np.euler_gamma+np.log(np.maximum(b, 1e-300))+exp1(np.maximum(b, 1e-300)))

class Emulsion:
    """The crystals of one film, grouped in coats, with tables of how many develop at each log exposure."""
    def __init__(s, F, cell, more=None):
        """The profile's crystal counts come from a formula that lets no light through between clouds. Here it does get through, which adds
        grain. So the number of crystals that share the dye is tuned until the simulated grain agrees with the published one: first for
        the layer as a whole (more), then at every exposure (crowd)."""
        s.F, s.cell = F, cell; s.more = np.ones(F.n) if more is None else more; s.crowd = np.ones((F.n, len(F.hh)), np.float32); s.build(); L = (.03, .08, .16, .28, .42, .56, .7, .82, .93)
        low = .5 if F.n == 3 or F.p["process"] == "C-41" else 1.          # with fewer crystals, opaque silver grains could no longer cover the film, and its grain is published at one density only
        for turn in range(2 if more is None else 0):
            s.more *= np.clip([np.exp(2*np.mean([np.log(a/b) for a, b in s.grain(i, seed=turn)])) for i in range(F.n)], .25, 4); s.build()
        for turn in range(3 if more is None else 0):
            for i in range(F.n):
                r = np.log([a/b for a, b in s.grain(i, L, 50+turn)]); r = np.convolve(np.pad(r, 1, mode="edge"), (.2, .6, .2), "valid"); share = np.maximum.accumulate(F.P[:, i])/F.amax[i]
                s.crowd[i] = np.clip(s.crowd[i]*np.exp(2*np.interp(share, L, r)), low, 10)
            s.build()
    def cloud(s): return [float(np.sqrt(np.average([c["sig"]**2 for c in l], weights=[c["Q"] for c in l]))) for l in s.layers]
    def grain(s, i, levels=(.12, .3, .5, .7, .88), seed=5):
        """(simulated, published) rms over a 48 um spot at several developments of layer i."""
        F, rng, r = s.F, np.random.default_rng(seed), int(48/s.cell); yy, xx = np.mgrid[0:r, 0:r]-(r-1)/2; disk = np.hypot(yy, xx) <= r/2; out = []
        for lev in levels:
            h = np.interp(lev*F.amax[i], np.maximum.accumulate(F.P[:, i])+1e-12*np.arange(len(F.hh)), F.hh); m = 18*r; d = 10.0**-s.dye(i, np.full((m, m), h), rng)
            v = -np.log10([d[y:y+r, x:x+r][disk].mean() for y in range(0, m, r) for x in range(0, m, r)]); out.append((v.std(), np.sqrt(F.grain_var(i, np.array([F.dev(i, np.array(h))/F.sub[i][:, 0]]), h)[0]/(np.pi*24**2))))
        return out
    def build(s):
        F, cell, s.layers = s.F, s.cell, []; h = F.hh
        for i, l in enumerate(F.done):
            sub = l["sublayers"]; q, n, d = (np.array([u[k] for u in sub]) for k in ("amount", "grains_per_um2", "diameter_um")); f = F.dev(i, h)/F.sub[i][:, 0]; c, fog = F.c[i], F.fog[i]; n = n*s.more[i]
            if F.rev: f, fog = 1-f, 0.0
            coats = []
            for lo, hi in ((COATS[0], 99), (COATS[1], COATS[0]), (0, COATS[1])) if F.n == 3 else ((0, 99),):
                k = (d > lo) & (d <= hi)
                if not k.any(): continue
                base = np.expm1(-c*fog)/np.expm1(-c); Q = q[k].sum()/(1-base)                                 # full density of the coat, fog included
                goal = (base+(1-base)*(f[:, k]@q[k])/q[k].sum())                                              # share of it wanted at each exposure
                g = -np.log1p((base+(1-base)*f[:, k])*np.expm1(-c))/c                        # developed share of each emulsion
                sig = np.sqrt(((np.average(d[k], weights=q[k]))/4)**2+(DIFFUSION if F.n == 3 or F.p["process"] == "C-41" else 0)**2)
                part = q[k]/q[k].sum()/n[k]; a = 2*np.pi*sig**2; J = a*ein(c*part/a)                          # what one crystal's cloud takes away on average
                want = -np.log1p(goal*np.expm1(-c)); have = (n[k]*g*J).sum(1)
                coats.append(dict(Q=Q, c=c, sig=sig, part=part, number=n[k]*g*(want/np.maximum(have, 1e-12))[:, None], fogged=Q*base))
            s.layers.append(coats)
        s.level()
    def patch(s, i, hn, rng):
        """Dye above the minimum density for a field of effective log exposures."""
        out = np.zeros(hn.shape, np.float32); A = s.cell**2; h = s.F.hh; t = np.clip((hn-h[0])/(h[1]-h[0]), 0, len(h)-2); j = t.astype(np.int32); w = (t-j).astype(np.float32)
        crowd = s.crowd[i][j]; boost = s.boost[i][j]*crowd
        for coat in s.layers[i]:
            X = np.zeros(hn.shape, np.float32)
            for k, part in enumerate(coat["part"]):
                T = coat["number"][:, k].astype(np.float32); X += (part/A)*rng.poisson(np.maximum((T[j]*(1-w)+T[j+1]*w)*A*boost, 0)).astype(np.float32)
            X = gaussian_filter(X/crowd, coat["sig"]/s.cell, truncate=3.5); out += coat["Q"]*np.expm1(-coat["c"]*X)/np.expm1(-coat["c"])-coat["fogged"]
        return out
    def level(s):
        """Published densities are averages of light over large spots. Tune the number of developed crystals until the light through the clouds agrees."""
        # boost goes on from the last result: five rounds from scratch end too low where clouds already cover the film
        h = s.F.hh; s.zero = []; s.boost = getattr(s, "boost", np.ones((s.F.n, len(h)), np.float32)); at = np.arange(0, len(h), 20); rng = np.random.default_rng(11); m = int(400/s.cell)
        for i in range(s.F.n):
            P = np.interp(h[at], h, s.F.P[:, i]); P = s.F.amax[i]-P if s.F.rev else P; use = (P > .02) & (P < .999*s.F.amax[i]); b = s.boost[i][at].astype(float); fogs = sum(c["fogged"] for c in s.layers[i])
            seen = lambda j, r: -np.log10(np.mean(10.0**-s.patch(i, np.full((m, m), h[at[j]]), r)))
            clear = len(at)-1 if s.F.rev else 0; zero = seen(clear, rng)                            # clear film: fog only
            for _ in range(5):
                for j in np.flatnonzero(use): b[j] = np.clip(b[j]*np.clip((P[j]+fogs)/max(seen(j, rng)-zero+fogs, 1e-3), .5, 2)**1.2, .1, 6)
                lo, hi = np.flatnonzero(use)[[0, -1]]; b[:lo], b[hi+1:] = b[lo], b[hi]; s.boost[i] = np.interp(h, h[at], b); zero = seen(clear, rng)
            s.zero.append(zero)
    def dye(s, i, hn, rng): return s.patch(i, hn, rng)-s.zero[i]

def lab_balance(E, L, grey, rng):
    """Factors on the light behind the film. level() tunes each layer alone, but paper and eye look through all three at once, which leaves a small steady cast. Like a lab, take it out on a grey card. grey: the log exposure at which each layer develops on it, uneven where film and light do not match."""
    w = min(int(1200/E.cell), 2400); F = E.F; light = L.through([E.dye(i, np.full((w, w), grey[i]), rng) for i in range(F.n)]).reshape(-1, L.tab.shape[1]).mean(0)
    return L.through([np.full((1, 1), v) for v in F.dye(F.neutral(np.asarray(grey)))])[0, 0]/light

class Light:
    """Light through the clouds: for each dye combination, the exposure of every paper layer, or the XYZ a viewer gets."""
    N = 28
    def __init__(s, F, K):
        s.top = F.amax*1.6+.6; s.low = np.full(F.n, -.35); ax = [np.linspace(l, t, s.N) for l, t in zip(s.low, s.top)]; a = np.stack(np.meshgrid(*ax, indexing="ij"), -1)
        T = 10.0**-F.density(a); W = (lamp(55, 65)[:, None]*K.S.T) if K else (ILL["D50"][:, None]*CMF); s.white = None if K else (10.0**-F.dmin*ILL["D50"])@CMF
        s.ref = (lamp(55, 65)*10.0**-F.density(mid_dye(F)))@K.S.T if K else None; s.tab = np.log(np.maximum(T@W, 1e-30)).astype(np.float32).reshape(-1, W.shape[1])
    def through(s, dyes):
        """Multilinear lookup. dyes: list of cell maps, one per layer."""
        n = len(dyes); idx, frac = [], []
        for d, l, t in zip(dyes, s.low, s.top): u = np.clip((d-l)/(t-l)*(s.N-1), 0, s.N-1.001); j = u.astype(np.int32); idx.append(j); frac.append((u-j).astype(np.float32))
        out = 0
        for corner in range(2**n):
            w, flat = 1, 0
            for k in range(n): b = corner >> k & 1; w = w*(frac[k] if b else 1-frac[k]); flat = flat*s.N+idx[k]+b
            out = out+w[..., None]*s.tab[flat]
        return np.exp(out)

def sample(M, y, x):
    """Bilinear reading of a photo-sized map at film-cell positions (in photo pixels)."""
    y, x = np.clip(y, 0, M.shape[0]-1.001), np.clip(x, 0, M.shape[1]-1.001); j, i = y.astype(int), x.astype(int); v, u = (y-j)[:, None].astype(np.float32), (x-i).astype(np.float32)
    r = M[j][:, i]*(1-u)+M[j][:, i+1]*u; q = M[j+1][:, i]*(1-u)+M[j+1][:, i+1]*u; return r*(1-v)+q*v

def tile(E, L, hn, y0, x0, ny, nx, cell, px, step, rng):
    m = int(np.ceil(7/cell)); Y, X = (y0+(np.arange(-m, ny*step+m)+.5)*cell)/px-.5, (x0+(np.arange(-m, nx*step+m)+.5)*cell)/px-.5
    d = [E.dye(i, sample(hn[..., i], Y, X), rng)[m:-m, m:-m] for i in range(E.F.n)]                   # ponytail: tiles draw their own margin crystals; a cloud cut by a tile edge is not continued
    return L.through(d).reshape(ny, step, nx, step, -1).mean((1, 3))

def develop(photo, film, paper=None, ev=0.0, cell=1.0, pixel=4.0, area=None, seed=1, frame=36.0, threads=10, log=print):
    t0 = time.time(); F = Material(film, 0, "film"); pid = F.p["default_print"] if paper is None else paper; K = Material(pid, 0, "print") if pid else None; step = max(1, round(pixel/cell)); pixel = step*cell
    H, W = photo.shape[:2]; px = frame*1000/max(H, W); log(f"film grid {px:.1f} um per photo pixel, {cell:g} um cells, {pixel:g} um per output pixel")
    E = Emulsion(F, cell); hn = latent(F, expose(F, photo), px, ev, cloud=E.cloud()).astype(np.float32); log(f"light and layer interaction done, emulsion ready ({time.time()-t0:.0f} s)")
    x0, y0, w, h = (v*1000 for v in area) if area else (0, 0, W*px, H*px); nx, ny = int(w/pixel), int(h/pixel); block = max(1, 1000//step)
    L = Light(F, K); gain = lab_balance(E, L, latent(F, expose(F, np.full((1, 1, 3), MID)), None, ev)[0, 0], np.random.default_rng(seed)); jobs = [(j, i) for j in range(0, ny, block) for i in range(0, nx, block)]; out = np.empty((ny, nx, K.n if K else 3), np.float32)
    def run(a):
        j, i = a; v = tile(E, L, hn, y0+j*pixel, x0+i*pixel, min(block, ny-j), min(block, nx-i), cell, px, step, np.random.default_rng((seed, j, i))); out[j:j+v.shape[0], i:i+v.shape[1]] = v
    with cf.ThreadPoolExecutor(threads) as pool:            # numpy and scipy let go of Python's lock while they work
        for n, _ in enumerate(pool.map(run, jobs), 1):
            if n % max(1, len(jobs)//10) == 0: log(f"  {100*n//len(jobs)} % ({time.time()-t0:.0f} s)")
    res = np.empty((ny, nx, 3), np.uint8); s = balance(F, K, ev) if K else None
    def show(a): v = out[a:a+64].astype(float)*gain; X = view(K, K.neutral(np.log10(v/L.ref)+s)) if K else v/L.white*WD50; res[a:a+64] = output(X)*255+.5
    with cf.ThreadPoolExecutor(threads) as pool: list(pool.map(show, range(0, ny, 64)))
    n = sum(F.sub[i][:, 3].sum()*E.more[i] for i in range(F.n))*w*h; log(f"{n/1e9:.1f} billion crystals, {nx} x {ny} pixels, {time.time()-t0:.0f} s"); return res

def check(films):
    for film in films:
        F = Material(film, 0, "film"); E = Emulsion(F, 1.0); rng = np.random.default_rng(3); yy, xx = np.mgrid[0:48, 0:48]; disk = np.hypot(yy-23.5, xx-23.5) <= 24
        for i in range(F.n):
            line = []
            for lev in (.1, .3, .6, .9):
                p = lev*F.amax[i]; h = np.interp(p, np.maximum.accumulate(F.P[:, i])+1e-12*np.arange(len(F.hh)), F.hh); d = 10.0**-E.dye(i, np.full((960, 960), h), rng)
                v = -np.log10(np.array([d[y:y+48, x:x+48][disk].mean() for y in range(0, 913, 48) for x in range(0, 913, 48)])); goal = np.sqrt(F.grain_var(i, np.array([F.dev(i, np.array(h))/F.sub[i][:, 0]]), h)[0]/(np.pi*24**2)); want = F.amax[i]-p if F.rev else p
                line.append(f"{v.mean():.2f}/{want:.2f} rms {1000*v.std():.1f}/{1000*goal:.1f}")
            print(f"{film:22s} layer {i}, {E.more[i]:.1f} x the formula's count: density and rms x1000, simulated/published:  "+"   ".join(line), flush=True)

if __name__ == "__main__":
    from PIL import Image
    Image.MAX_IMAGE_PIXELS = None
    if sys.argv[1] == "check": check(sys.argv[2:] or ["kodak_portra_400", "kodak_vision3_500t", "fujifilm_velvia_100", "kodak_tri_x_400"]); sys.exit()
    ap = argparse.ArgumentParser(); ap.add_argument("photo"); ap.add_argument("film"); ap.add_argument("out"); ap.add_argument("paper", nargs="?")
    for k, v in (("ev", 0), ("recover", 1), ("cell", 1), ("pixel", 4), ("seed", 1), ("threads", 10)): ap.add_argument("--"+k, type=float, default=v)
    ap.add_argument("--area", type=float, nargs=4); o = ap.parse_args(); size = max(Image.open(o.photo).size)
    Image.fromarray(develop(load_photo(o.photo, min(size, 9000), o.recover), o.film, o.paper, o.ev, o.cell, o.pixel, o.area, int(o.seed), threads=int(o.threads), log=lambda m: print(m, flush=True))).save(o.out, quality=96, subsampling=0); print(o.out)
