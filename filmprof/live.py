"""The film at any minute of its development and at any magnification, from the whole photo down to single crystals.

  python live.py sample                                  writes core/tests/live.json, which the Rust engine is tested against
  python live.py PHOTO FILM OUT.jpg [--at 0.5,0.5] [--wide 48] [--minute N] [--cut] [--bath 0 --minutes N --celsius N --agitation gentle] [--ev 0]

Same law as the rest of the engine (crystals.py, chemistry.py, develop.py):
 - Crystals are not stored. Each size class has its own grid of cells on the film, and whole-number hashing gives every cell its crystals, so the
   same place always shows the same ones, and a changed setting moves each crystal smoothly instead of rolling new dice.
 - A crystal that caught 6 photons develops, as do a few by chance (fog). It starts at a random moment, sooner the more photons it caught, and then
   turns to silver, ever slower: 1 - (1 - t / life)^2. In colour film the used-up developer makes dye around it.
 - Where clouds overlap they use the same coupler, so each makes less dye than it would alone.
 - How much dye a layer has at any minute comes from the normal engine: the film developed for that many minutes.
 - What is too small to see is drawn as an average: black silver and pale, undeveloped salt. Crystals fade in by size while zooming in.
The hashing, the averages and the fading were worked out with the interface's prototype (work/ui). Same as core/src/live.rs.
"""
import argparse, functools, json
import numpy as np
from scipy.ndimage import gaussian_filter, map_coordinates
from scipy.special import log_ndtr
import chemistry, crystals
from microscope import DEPTH
from reference import *

SLIDE_SECOND = 6.0      # minutes in the colour developer of E-6, after the first developer
STEPS = 10              # development is worked out at this many even times
CELL, SLOTS = 6, 12     # crystals per cell: mean, and most (leaves out under 0.3 %)
HEX = np.sqrt(27)/8*1.09        # mean area of a hexagonal crystal over its mean diameter squared, sizes varying by 30 %
SILVER = .9             # share of the light a black crystal takes in black-and-white film
BASE, SLAB, DEEPER = 3.0, .9, 2.2       # the cut: um of film base shown, half its thickness in crystals, and how much deeper the dye is drawn
TINT = np.array([[.36, .5, 1], [.3, .8, .45], [1, .36, .36]]); GREY, SALT, BLACK, SPECK, CREAM = (np.array(v) for v in ([.9, .9, .92], [.97, .95, .9], [.065, .065, .075], [1, .98, .86], [.96, .94, .89]))
grown = lambda t, life: 1-(1-np.clip(t/life, 0, 1))**2
def step(a, b, x): t = np.clip((x-a)/(b-a), 0, 1); return t*t*(3-2*t)
mix = lambda a, b, t: a+(b-a)*t

def hashed(x, y, z, w):
    """Four random numbers for four whole numbers: PCG 4D, 32 bit, top 24 bits."""
    v = [np.asarray(q).astype(np.int64).astype(np.uint32) for q in np.broadcast_arrays(x, y, z, w)]; u = np.uint32
    with np.errstate(over="ignore"):
        x, y, z, w = (q*u(1664525)+u(1013904223) for q in v)
        for turn in (0, 1):
            x = x+y*w; y = y+z*x; z = z+x*y; w = w+y*z
            if not turn: x, y, z, w = (q ^ (q >> u(16)) for q in (x, y, z, w))
    return np.stack([q >> u(8) for q in (x, y, z, w)], -1)
random4 = lambda *a: hashed(*a)/2.0**24
CHANCE = np.cumsum([np.exp(-CELL)*CELL**k/np.prod(np.arange(1, k+1)) for k in range(SLOTS)])
def photons_at(q, m):
    """Photons at quantile q of a Poisson distribution. Above a mean of 25 a close formula."""
    c = np.clip(q, 1e-6, .999999); out = np.maximum(0, np.floor(m+np.sqrt(m)*(c**.135-(1-c)**.135)/.1975+.5)); k = m <= 25; p = np.exp(-m[k]); s, n, open_ = p.copy(), np.zeros(k.sum()), q[k] > p
    for i in range(1, 61): p = p*m[k]/i; s = s+p; n[open_] = i; open_ &= q[k] > s
    out[k] = n; return out
def below6(m): return np.exp(-np.minimum(m, 700))*sum(m**k/np.prod(np.arange(1., k+1)) for k in range(6))*(m <= 60)

@functools.lru_cache(1)
def thin_table():
    """For a density of 0 to 4 (192 columns) whose grain has a spread of 0 to 4 (64 rows): how far to shift the middle of a bell curve, cut off at zero, so that its average light is still 10^-density."""
    d, s = np.meshgrid(np.linspace(0, 4, 192), np.linspace(0, 4, 64)[1:]); want = 10.0**-d; b = np.log(10); lo, hi = -3*s, d+b*s*s/2+1e-6
    for _ in range(40):
        m = (lo+hi)/2; light = ndtr(-m/s)+np.exp(-b*m+(b*s)**2/2+log_ndtr(m/s-b*s)); more = light > want; lo, hi = np.where(more, m, lo), np.where(more, hi, m)
    return np.vstack([np.zeros(192), (lo+hi)/2-d])
def thin(d, dev, sd):
    """Density with grain. Grain makes some spots thin and others dense, and a thin spot lets through more than a dense one holds back; the shift keeps the average light."""
    return np.maximum(d+dev+map_coordinates(thin_table(), [np.clip(sd, 0, 4)/4*63, np.clip(d, 0, 4)/4*191], order=1), 0)

class Live:
    def __init__(s, photo, film, chem=None, ev=0.0, frame=36.0, seed=1, dev=0):
        N = s.N = Material(film, 0, "film"); p = N.p; chem = {k: v for k, v in (chem or {}).items() if v is not None}; s.seed, s.thick = seed, "thick crystals" in p["sources"].get("crystals", "")
        if not p.get("baths"): raise ValueError("no one develops this film at home, so its development is not simulated")
        s.about = dev > 0 and not chem; s.F = F = Material(film, dev if s.about else 0, "film", chem if set(chem)-{"bath"} else None); b = s.bath = p["baths"][chem.get("bath", 0)]
        s.minutes, s.less = equal_minutes(film, dev) if s.about else (chem.get("minutes") or b["minutes"], 0.0); chem = s.chem = {**chem, "minutes": s.minutes}; s.slide, s.dyed, s.life = N.rev, N.n == 3 or p["process"] == "C-41", b["life"]
        clock = lambda t: chemistry.clock(b, t, chem.get("celsius"), chem.get("agitation", "normal")); s.end, s.hot = clock(s.minutes); s.pace = (s.end-clock(.9*s.minutes)[0])/(.1*s.minutes); s.total = s.minutes+(SLIDE_SECOND if s.slide else 0)
        H, W = photo.shape[:2]; s.px = frame*1000/max(H, W); s.frame = np.array([W, H])*s.px; L = p["layers"]; E = expose(N, photo)
        E = np.stack([halo_light(E[..., i], s.px, p["base"], L[i].get("back_density", 0), L[i]["halation"], p["mtf_cycles"], L[i]["mtf"]) for i in range(N.n)], -1); s.light = np.log10(np.maximum(E, 1e-6)/MID)+F.h0+.30103*ev
        s.steps = {}; s.classes, s.coats = [], []; last = s.at_time(STEPS)
        for i, (new, old) in enumerate(zip(last.done, N.done)):
            new, d = new["sublayers"], np.array([q["diameter_um"] for q in old["sublayers"]]); c, fog = F.c[i], 0.0 if N.rev else last.fog[i]; base = np.expm1(-c*fog)/np.expm1(-c)
            for k, (lo, hi) in enumerate(((COATS[0], 99), (COATS[1], COATS[0]), (0, COATS[1])) if N.n == 3 else ((0, 99),)):
                sel = [j for j in np.flatnonzero((d > lo) & (d <= hi)) if old["sublayers"][j]["amount"] > 0 and old["sublayers"][j].get("grains_per_um2")]; Q = sum(new[j]["amount"] for j in sel)
                if not sel: continue
                sig = np.sqrt((sum(new[j]["amount"]*d[j] for j in sel)/Q/4)**2+(DIFFUSION if s.dyed else 0)**2); s.coats.append(dict(layer=i, coat=k, full=Q/(1-base), c=c, sig=sig))
                for j in sel:
                    n = old["sublayers"][j]["grains_per_um2"]*p["grain"]["count"][i]; s.classes.append(dict(id=int(i*32+j+1024*(seed-1)), sub=int(j), layer=i, coat=k, n=n, d=d[j], center=old["sublayers"][j]["center"], reach=10.0**(old["sublayers"][j]["center"]-new[j]["center"]),
                        part=new[j]["amount"]/Q/n, fog=last.fog[i], z=DEPTH[N.n][i][k] if N.n == 3 else (.3, 8.0), sig=sig, cell=np.sqrt(CELL/n)))
        s.area = np.array([sum(c["n"]*HEX*c["d"]**2 for c in s.classes if c["layer"] == i) for i in range(N.n)]); s.clump = np.array([sum(c["n"]*(HEX*c["d"]**2)**2 for c in s.classes if c["layer"] == i) for i in range(N.n)])/s.area
        s.classes.sort(key=lambda c: (sum(c["z"]), -c["d"]))
        y, x = ((np.arange(6)+.5)/6*H).astype(int), ((np.arange(8)+.5)/8*W).astype(int); end = s.film(s.dye(s.develop(s.light[y][:, x], 1.0)[0], 1.0))**2.2; s.lamp = float(np.clip(.3/max((end@[.2126, .7152, .0722]).mean(), .02), 1, 5))
    def at_time(s, k):
        """The film after k tenths of its development."""
        if k not in s.steps:
            M = Material(s.N.p["id"], 0, "film", {**s.chem, "minutes": max(s.minutes*k/STEPS, .1)}); M.yield_ = chemistry.response(chemistry.clock(s.bath, max(s.minutes*k/STEPS, .1), s.chem.get("celsius"), s.chem.get("agitation", "normal"))[0], s.bath["life"], s.bath["fog"], s.hot, s.bath["order"])[0]; s.steps[k] = M
        return s.steps[k]
    def develop(s, x, run):
        """Arriving log exposures to development, its grain (variance times area) and the area of silver, after a share of the development."""
        t = np.clip(run, 0, 1)*STEPS; k = min(int(t), STEPS-1); a, b = s.once(x, k), s.once(x, k+1); return [u+(v-u)*(t-k) for u, v in zip(a, b)]
    def once(s, x, k):
        if not k: return [np.zeros(x.shape)]*3
        G, D = (s.F if k == STEPS else s.at_time(k)), s.at_time(k); off = 0 if k == STEPS else s.less; h = x-off; r = h-G.neutral(h)@G.M.T; out = [np.zeros(x.shape) for _ in range(3)]
        for i in range(G.n):
            e = np.interp(r[..., i], G.hh-G.P@G.M[i], G.hh); dev = np.interp(e, G.hh, G.P[:, i]); q = G.sub[i]; f = G.dev(i, G.hh)/q[:, 0]
            if s.about and k < STEPS: T = s.at_time(STEPS); dev = dev*np.clip(np.interp(e+off, s.F.hh, s.F.P[:, i])/np.maximum(np.interp(e, T.hh, T.P[:, i]), 1e-4), .4, 2.5)
            o = s.less if k == STEPS else 0; u = np.array([[D.sub[i][c["sub"], 1], D.sub[i][c["sub"], 2], c["n"]*c["d"]**2] for c in s.classes if c["layer"] == i])
            silver = (ndtr((G.hh[:, None]-o-u[:, 0])/u[:, 1])@u[:, 2])*HEX*D.yield_; out[0][..., i] = dev; out[1][..., i] = np.interp(e, G.hh, G.grain_var(i, f, G.hh)); out[2][..., i] = np.interp(e, G.hh, silver)
        return out
    def dye(s, dev, second): return (s.F.amax-np.clip(dev, 0, s.F.amax))*grown(second, 1) if s.slide else np.minimum(dev, s.F.amax)
    def film(s, a):
        """Dyes on a light table, as shown on a screen."""
        return np.clip(output((10.0**-s.F.density(a)*ILL["D50"])@CMF/(CMF[:, 1]@ILL["D50"])), 0, 1)
    def effective(s, um):
        """Log exposure at which each layer ends up developing, at places on the film."""
        x = s.arriving(um[:, 0], um[:, 1]); G = s.F; r = x-G.neutral(x)@G.M.T; return np.stack([np.interp(r[:, i], G.hh-G.P@G.M[i], G.hh) for i in range(G.n)], -1)-s.less
    def arriving(s, x, y): return np.stack([map_coordinates(s.light[..., i], [y/s.px-.5, x/s.px-.5], order=1, mode="nearest") for i in range(s.N.n)], -1)
    def crystals(s, x0, y0, x1, y1, want=lambda c: True):
        """Every crystal in a part of the film: a list of columns per class."""
        out = []
        for c in s.classes:
            if not want(c): continue
            w = c["cell"]; i, j = np.meshgrid(np.arange(np.floor(x0/w), np.floor(x1/w)+1), np.arange(np.floor(y0/w), np.floor(y1/w)+1)); i, j = i.ravel(), j.ravel()
            n = np.searchsorted(CHANCE, random4(i, j, c["id"], -1)[:, 0]); i, j, k = np.repeat(i, n), np.repeat(j, n), np.concatenate([np.arange(v) for v in n]) if len(n) else np.zeros(0); r = random4(i, j, c["id"], 3*k); x, y = (i+r[:, 0])*w, (j+r[:, 1])*w
            on = (x >= max(x0, 0)) & (x <= min(x1, s.frame[0])) & (y >= max(y0, 0)) & (y <= min(y1, s.frame[1])); i, j, k, x, y, r = i[on], j[on], k[on], x[on], y[on], r[on]; e = random4(i, j, c["id"], 3*k+1)
            tall = c["z"][0]+r[:, 2]*(c["z"][1]-c["z"][0]); size = np.exp(crystals.LN_SPREAD*np.sqrt(-2*np.log(1-e[:, 0]))*np.cos(2*np.pi*e[:, 1])-crystals.LN_SPREAD**2/2); mean = np.minimum(10.0**(s.effective(np.c_[x, y])[:, c["layer"]]-c["center"]+crystals.CENTRE)*size**2/(1+crystals.SPREAD**2), 1e6)
            plate = c["d"]*size if s.thick else crystals.thickness(c["d"]*size); got = photons_at(e[:, 2], mean); ready = (e[:, 2] > below6(mean*c["reach"])) | (e[:, 3] < c["fog"]); rate = s.bath["fog"]+(np.maximum(got, .5)/chemistry.KNEE)**s.bath["order"]*np.log(2)
            out.append((c, dict(x=x, y=y, z=np.maximum(tall, plate/2), plate=plate, turn=r[:, 3], d=c["d"]*size, photons=got, start=np.where(ready, -np.log1p(-random4(i, j, c["id"], 3*k+2)[:, 0]*-np.expm1(-rate*s.end))/rate, np.inf))))
        return out
    def clock(s, run): return max(s.end-(1-run)*s.minutes*s.pace, 0.0)
    def silver(s, start, run, second): a = grown(np.maximum(s.clock(run)-start, 0), s.life); return np.where(np.isinf(start), grown(second, 1), a) if s.slide else a
    def share(s, start, run, second):
        """What each crystal gives to the dye, relative to the most possible at that time."""
        return np.isinf(start)*float(second > 0) if s.slide else s.silver(start, run, 0)/max(grown(s.clock(run), s.life), 1e-9)
    def clouds(s, found, run, second, at, shape, cell, cut=None):
        """Dye where the clouds of these crystals are, before it is brought to the engine's average. at: left and top of the grid."""
        dye = np.zeros((s.N.n, *shape))
        for o in s.coats:
            X = np.zeros(shape)
            for c, g in found:
                if (c["layer"], c["coat"]) != (o["layer"], o["coat"]): continue
                a = c["part"]*s.share(g["start"], run, second)
                if cut is None:
                    i, j = np.floor((g["x"]-at[0])/cell).astype(int), np.floor((g["y"]-at[1])/cell).astype(int); on = (i >= 0) & (j >= 0) & (i < shape[1]) & (j < shape[0]); np.add.at(X, (j[on], i[on]), a[on]/cell**2)
                else:
                    a = a*DEEPER/(2*np.pi*o["sig"]**2)*np.exp(-(g["y"]-cut)**2/(2*o["sig"]**2)); on = a > 1e-5; bell = lambda n, at, v: np.exp(-((np.arange(n)+.5)[:, None]*cell+at-v[on])**2/(2*o["sig"]**2)); X += (bell(shape[0], at[1], 29-BASE-g["z"])*a[on])@bell(shape[1], at[0], g["x"]).T
            if cut is None: X = gaussian_filter(X, np.sqrt(max(o["sig"]**2-cell**2/12, 0))/cell, mode="constant")
            dye[o["layer"]] += o["full"]*np.expm1(-o["c"]*X)/np.expm1(-o["c"])
        return np.moveaxis(dye, 0, -1)
    def picture(s, x, y, wide, w, h, run=1.0, second=None, bleach=0.0, fix=0.0, exposed=1.0, cut=False, layer=None, grain=1.0, point=1.0, back=(.125, .133, .149)):
        """One picture around a place on the film, um. run, second: share done of the first and second development."""
        second = float(run >= 1) if second is None else second; n, pitch, tall = s.N.n, wide/w, wide*h/w; g2 = grown(second, 1) if s.slide else 1.0; q = lambda m: (np.arange(m)+.5)*pitch; X, Y = np.meshgrid(x-wide/2+q(w), y-tall/2+q(h)); fade = lambda c: step(3.2, 7, c["d"]*point/pitch)
        seen = np.array([sum(fade(c)*c["n"]*HEX*c["d"]**2 for c in s.classes if c["layer"] == i) for i in range(n)])/s.area; micro = 0 if cut else step(0, 1, np.log(200/wide)/np.log(200/75)); iso = (1 if cut else micro) if layer is not None and n == 3 else 0; keep = np.array([1 if layer in (None, i) else 1-iso for i in range(n)])
        near = (micro > 0 or cut) and (run > 0 or second > 0); far = max(3.3*o["sig"] for o in s.coats); found = s.crystals(x-wide/2-far, y-tall/2-far, x+wide/2+far, y+tall/2+far, lambda c: near or cut or fade(c) > 0) if near or cut or seen.any() else []; raw = 0
        if near:
            cell = min(o["sig"] for o in s.coats)/2.3; gw, gh = int(np.ceil((wide+2*far)/cell)), int(np.ceil((tall+2*far)/cell)); C = s.clouds(found, run, second, (x-wide/2-far, y-tall/2-far), (gh, gw), cell); gx, gy = (np.arange(gw)+.5)*cell+x-wide/2-far, (np.arange(gh)+.5)*cell+y-tall/2-far
            inside = np.ix_(abs(gy-y) < tall/2, abs(gx-x) < wide/2); want = s.dye(s.develop(s.arriving(*np.meshgrid(gx[abs(gx-x) < wide/2], gy[abs(gy-y) < tall/2])), run)[0], second); level = np.clip(want.mean((0, 1))/np.maximum(C[inside].mean((0, 1)), 1e-5), 0, 30)
            if not cut: raw = np.stack([map_coordinates(C[..., i], [(Y-gy[0])/cell, (X-gx[0])/cell], order=1, mode="nearest") for i in range(n)], -1)*level
        if cut:
            cw = int(np.clip(wide/.45, 64, 200)); ch = max(8, round(cw*h/w)); c = wide/cw; D = s.clouds(found, run, second, (x-wide/2, 14.5-tall/2), (ch, cw), c, cut=y)*keep*level if near and s.dyed else np.zeros((ch, cw, n)); S = s.film(D)
            O = np.stack([map_coordinates(S[..., k], [q(h)[:, None]/c-.5+0*X, q(w)[None]/c-.5+0*X], order=1, mode="nearest") for k in range(3)], -1); up = (14.5+tall/2-q(h))[:, None, None]; skin = BASE+(23 if n == 3 else 9); f = step(BASE-pitch, BASE+pitch, up)*(1-step(skin-pitch, skin+pitch, up)); back = np.array(back); O = mix(np.where(up < BASE, mix(back, O, .45), back), O, f)
        else:
            P, V, S = s.develop(s.arriving(X, Y), run); even = s.dye(P, second); sig = np.mean([o["sig"] for o in s.coats]); z = s.noise(X, Y, pitch, sig)[..., :n]; wide_ = g2*np.sqrt(np.maximum(V, 0)); dev = grain*wide_/np.sqrt(pitch**2+4*np.pi*sig**2)*z*np.sqrt(1-micro); sd = wide_*np.sqrt(grain**2*(1-micro)/(pitch**2+4*np.pi*sig**2)+micro/(4*np.pi*sig**2)); calm = S*keep; S = np.maximum(S+grain*np.sqrt(np.maximum(S, 0)*s.clump/(pitch**2+4*s.clump)/np.maximum(1-seen, .1))*z, 0)
            if micro: dev = dev+(raw-even)*np.sqrt(micro)          # two unrelated patterns: share out their spread, not their values, or the grain would fade halfway
            S = S*keep; rest = np.maximum(s.area*keep-S, 0); black = S+rest*g2 if s.slide else S; rest = rest*(1-g2) if s.slide else rest; b = bleach*s.dyed; rest = (rest+black*b)*(1-fix); black = black*(1-b)
            lit = lambda a: (lambda c: c/(1+np.maximum(c-.8, 0)))(s.film(a)**2.2*(1+(s.lamp-1)*(second if s.slide else run))); spots = [None]*3+[lit(thin(even, dev, sd)*keep if s.dyed else thin(np.maximum(even*keep-SILVER*.4343*calm*seen, 0), dev*keep*np.sqrt(1-seen), sd*np.sqrt(1-seen)))**(1/2.2)]; part = [0]*3+[np.ones(X.shape)]; veil = .17 if n == 3 else .34
            for i in range(n-1, -1, -1):          # crystals cover at random, so a spot was never blackened, or last in one of the layers. Pale salt above lies over it
                k = np.exp(-veil*rest[..., i]*(1-seen[i]))[..., None]; e = np.exp(-black[..., i]*(1-seen[i])) if s.dyed else np.ones(X.shape); part[i] = sum(part[j]*(1-e) for j in range(i+1, 4))
                for j in range(i+1, 4):
                    part[j] = part[j]*e
                    if spots[j] is not None: spots[j] = mix(CREAM, spots[j], k)
                spots[i] = mix(CREAM, np.full(3, .08), np.sqrt(k))
            O = np.minimum(sum(a[..., None]*v**2.2 for a, v in zip(part, spots) if v is not None), 1)**(1/2.2)
        for c, g in found:
            k = (max(.25, fade(c)) if cut else fade(c))*keep[c["layer"]]**2
            if k >= .01 and not (s.dyed and fix >= 1): s.draw(O, c, g, k, (x, y), wide, run, second, bleach*s.dyed, fix, exposed, cut, 1 if cut or n == 1 else .5+.5*iso)
        return np.clip(O, 0, 1)
    def draw(s, O, c, g, weight, at, wide, run, second, bleach, fix, exposed, cut, quiet):
        h, w = O.shape[:2]; pitch = wide/w; tall = h*pitch; silver = s.silver(g["start"], run, second); tint = TINT[c["layer"]] if s.N.n == 3 else GREY
        for m in np.flatnonzero(abs(g["y"]-at[1]) <= SLAB) if cut else range(len(silver)):
            r = g["d"][m]/2/pitch; ry = max(g["plate"][m]/2/pitch, 1.1) if cut else r; X, Y = (g["x"][m]-at[0]+wide/2)/pitch, ((14.5+tall/2-BASE-g["z"][m]) if cut else g["y"][m]-at[1]+tall/2)/pitch; span = lambda v, r, n: slice(int(np.clip(v-1.12*r-1, 0, n)), int(np.ceil(np.clip(v+1.12*r+1, 0, n)))); xs, ys = span(X, r, w), span(Y, ry, h)
            if xs.start >= xs.stop or ys.start >= ys.stop: continue
            t = g["turn"][m]*2*np.pi; dx, dy = np.meshgrid(np.arange(xs.start, xs.stop)+.5-X, np.arange(ys.start, ys.stop)+.5-Y); cos, sin = (1, 0) if cut else (np.cos(t), np.sin(t)); u, v = (dx*cos+dy*sin)/r, (dy*cos-dx*sin)/ry; speck = np.cos(3*t)/2, 0 if cut else np.sin(3*t)/2; a, b = abs(u), abs(v)
            d, soft = (np.maximum(a, b), np.where(a > b, 1/r, 1/ry)) if cut else (np.maximum(a, a/2+b*.8660254)/.866, 1.3/r); inside = 1-step(1-soft, 1+.2*soft, d); k = silver[m]; far = abs(u-speck[0]) if cut else np.hypot(u-speck[0], v-speck[1]); R = k*(1+.5*k) if cut else .91*np.sqrt(k)*(1+.65*k*k); e = np.maximum(soft, .03); s_ = np.ones(u.shape) if k > .995 else 1-step(R-e, R+e, far) if k > 0 else np.zeros(u.shape)
            small = step(.8, 5, r); rim = step(1-2.4*soft, 1-1.2*soft, d); black = s_*(1-bleach); glow = step(2, 9, g["photons"][m]*exposed)*(1-s_)*step(max(.2, 2.2/r), 0, np.hypot(u-speck[0], v-speck[1])); al = np.maximum(mix(mix(.34, .17+.5*rim, small)*quiet, .96 if cut else .9, black), glow)*inside*weight*(1-fix*(1 if s.dyed else 1-s_))
            O[ys, xs] = mix(O[ys, xs], mix(mix(mix(SALT, tint, .5 if cut else .34*small), BLACK, black[..., None]), SPECK, glow[..., None]), al[..., None])
    def noise(s, X, Y, pitch, sig):
        """Noise that stays where it is on the film, as coarse as the film that a pixel averages over (its neighbours' shared clouds included): a mix of the two closest sizes, and close up soft clouds as large as the film's own."""
        def bell(i, j, k): a, b = random4(i, j, k, 11), random4(i, j, k, 12); f = lambda u, v: np.sqrt(-2*np.log(1-u))*np.cos(2*np.pi*v); return np.stack([f(a[..., 0], a[..., 1]), f(a[..., 2], a[..., 3]), f(b[..., 0], b[..., 1])], -1)
        tag = 4096*(s.seed-1); a = step(3.3, 1.8, pitch/sig); l = np.log2(np.sqrt(pitch**2+4*np.pi*sig**2)/1.6); k = int(np.floor(l)); f = (l-k)*np.pi/2; speckle = lambda k: bell(np.floor(X/(1.6*2.0**k)), np.floor(Y/(1.6*2.0**k)), 1000+k+tag); n = 0
        if a < 1: n = (speckle(k)*np.cos(f)+speckle(k+1)*np.sin(f))*np.sqrt(1-a)
        if a > 0:
            R = 3.02*sig; i, j = np.floor(X/R), np.floor(Y/R); m = 0
            for q in (-1, 0, 1):
                for p in (-1, 0, 1): r = random4(i+p, j+q, 999+tag, 13); d = np.maximum(0, 1-(i+p+r[..., 0]-X/R)**2-(j+q+r[..., 1]-Y/R)**2); m = m+bell(i+p, j+q, 999+tag)*(d**3)[..., None]
            n = n+m*1.49*np.sqrt(a)
        return n
    def lost(s, hit, x, y, start, run, second):
        """Share of its dye a crystal of class `hit` loses because its neighbours used the same coupler."""
        o = next(o for o in s.coats if (o["layer"], o["coat"]) == (hit["layer"], hit["coat"])); R = 3.7*o["sig"]; far = grown(second, 1) if s.slide else grown(s.clock(run), s.life)/grown(s.end, s.life); q = 0
        for c, g in s.crystals(x-R, y-R, x+R, y+R, lambda c: (c["layer"], c["coat"]) == (hit["layer"], hit["coat"])): d2 = (g["x"]-x)**2+(g["y"]-y)**2; q += (c["part"]*s.share(g["start"], run, second)*np.exp(-d2/(2*o["sig"]**2))*(d2 > 1e-9)).sum()/(2*np.pi*o["sig"]**2)
        return float(-np.expm1(-o["c"]*far*q))
    def held_back(s, x, run): return s.develop(x, run)[0]@s.F.M.T/.30103

def equal_minutes(film, dev):
    """Minutes after which a grey card is as dense as on a published curve, which comes without a time, and by how much less light (log) the film got.
    The card is exposed as that curve's speed asks for: where the profile gives the grey card's exposure, every curve is drawn with its own speed's grey card there."""
    G = Material(film, dev, "film"); p = G.p; d = p["developments"][dev]; less = np.log10(d["ei"]/p["iso"]) if p.get("h_mid") and d.get("ei") else 0.0; b = p["baths"][0]; dense = lambda M, h: M.dye(M.neutral(np.full(M.n, h))).sum()*(-1 if M.rev else 1)
    lo, hi = b["minutes"]*.2, b["minutes"]*5
    for _ in range(24): mid = (lo+hi)/2; lo, hi = (mid, hi) if dense(Material(film, 0, "film", {"minutes": mid}), G.h0-less) < dense(G, G.h0) else (lo, mid)
    return (lo+hi)/2, float(less)

def sample():
    """Numbers for the Rust engine: an even grey card, 300 x 200 pixels on a 36 mm frame."""
    out = {"note": "Made by filmprof/live.py: an even grey card (0.184). Crystals between 0 and 2 um from the frame's corner: class, x, y, height, diameter, photons, start; pictures of 320 x 180 pixels around the middle: run, second, bleach, fix, width in um, cut, mean of the display values",
           "hash": [{"in": q, "out": hashed(*q).tolist()} for q in ([0, 0, 0, -1], [1, 2, 3, 4], [-5, 700, 33, 2], [2147483647, -2147483648, 70, 35])], "films": {}, "pushes": {}}
    for f in ("kodak_portra_400", "kodak_tri_x_400", "fujifilm_velvia_100"):
        v = Live(np.full((200, 300, 3), .184), f); x = v.light[100, 150][None]; r = lambda a, n=4: np.asarray(a, float).round(n).tolist()
        states = [(.5, 0, 0, 0), (1, 0, 0, 0)]+([(1, .5, 0, 0), (1, 1, 1, 1)] if v.slide else [(1, 0, 1, 1)]); mean = lambda *a, **k: r(v.picture(18000, 12000, *a, **k).mean((0, 1)))
        found = v.crystals(0, 0, 2, 2)
        out["films"][f] = {"life_minutes": r(v.life/v.pace), "salt_area": r(v.area), "clump": r(v.clump), "lamp": r(v.lamp),
            "crystals": [[c["id"], *(float(np.round(g[k][m], 4)) if np.isfinite(g[k][m]) else -1 for k in ("x", "y", "z", "d", "photons", "start"))] for c, g in found for m in range(len(g["x"]))],
            "steps": [{"run": t, "development": r(v.develop(x, t)[0][0]), "silver_area": r(v.develop(x, t)[2][0]), "held_back_stops": r(v.held_back(x, t)[0])} for t in (0, .25, .5, .75, 1)],
            "pictures": [[*q, wide, cut, mean(wide, 320, 180, *q, cut=cut)] for q in states for wide, cut in ((36000, False), (1000, False), (150, False), (30, False), (48, True))]}; print(f, flush=True)
    for q in sorted((ROOT/"profiles/film").glob("*.json")):
        p = json.loads(q.read_text("utf-8")); more = [{"development": i, "name": d["name"], "minutes": round(equal_minutes(p["id"], i)[0], 2)} for i, d in enumerate(p["developments"]) if i] if p["baths"] else []
        if more: out["pushes"][p["id"]] = more
    (ROOT/"core/tests/live.json").write_text(json.dumps(out, separators=(",", ":"))+"\n", "utf-8")

if __name__ == "__main__":
    if sys.argv[1:] == ["sample"]: sample(); sys.exit()
    from PIL import Image
    ap = argparse.ArgumentParser(); ap.add_argument("photo"); ap.add_argument("film"); ap.add_argument("out"); ap.add_argument("--at", type=lambda v: tuple(map(float, v.split(","))), default=(.5, .5)); ap.add_argument("--wide", type=float, default=48); ap.add_argument("--minute", type=float); ap.add_argument("--cut", action="store_true"); ap.add_argument("--ev", type=float, default=0)
    ap.add_argument("--bath", type=int, default=0); ap.add_argument("--minutes", type=float); ap.add_argument("--celsius", type=float); ap.add_argument("--agitation"); o = ap.parse_args()
    v = Live(load_photo(o.photo, 3000), o.film, {k: getattr(o, k) for k in ("bath", "minutes", "celsius", "agitation")}, o.ev); t = v.total if o.minute is None else o.minute; done = float(o.minute is None)
    Image.fromarray((v.picture(*(np.array(o.at)*v.frame), o.wide, 960, 580, min(t/v.minutes, 1), max(t-v.minutes, 0)/SLIDE_SECOND, done, done, cut=o.cut)*255+.5).astype(np.uint8)).save(o.out)
