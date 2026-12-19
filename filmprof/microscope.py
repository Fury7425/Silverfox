"""Look at the film itself: every silver halide crystal in a tiny patch, its photons, and the dye clouds it leaves.

  python microscope.py PHOTO FILM X Y OUT.png [--recover 1]     X, Y: place in the photo, 0 to 1

Crystal sizes and counts come from the film's profile (crystals.py), the clouds from develop.py. Depths are the order and gelatin
amounts of Kodak's patent film 101, scaled to its measured 24.2 um. Where each crystal lies within its coat is random.
"""
import argparse
import numpy as np
from PIL import Image, ImageDraw
from scipy.ndimage import map_coordinates
import crystals
from develop import COATS, Emulsion, Light
from reference import *

LIGHT = {3: ((60, 110, 255), (60, 230, 120), (255, 60, 70)), 1: ((235, 235, 235),)}
DEPTH = {3: (((20.1, 21.9), (17.1, 20.1), (17.1, 20.1)), ((14.4, 16.2), (12.0, 14.4), (10.3, 12.0)), ((7.6, 9.5), (5.7, 7.6), (3.2, 5.7))), 1: (((0, 8),)*3,)}   # um above the base: fast, middle, slow coat of blue, green, red

def crystals_in(F, E, i, size, field, rng):
    """Each crystal one by one: place, diameter, photons absorbed, developed or not. Yields one group per emulsion."""
    for s in F.p["developments"][0]["layers"][i]["sublayers"]:
        n = rng.poisson(s["grains_per_um2"]*E.more[i]*size*size); xy = rng.random((n, 2))*size; d = s["diameter_um"]*np.exp(crystals.LN_SPREAD*rng.standard_normal(n)-crystals.LN_SPREAD**2/2)
        mean = 10**(field(i, xy[:, 0], xy[:, 1])-s["center"]+crystals.CENTRE)*(d/s["diameter_um"])**2/(1+crystals.SPREAD**2)     # photons for a crystal of this size
        photons = rng.poisson(np.minimum(mean, 1e6)); fogged = rng.random(n) < F.p["developments"][0]["layers"][i]["fog"]
        yield s["diameter_um"], xy, d, photons, (photons >= crystals.THRESHOLD) | fogged

def view_at(photo, film, x, y, out, recover=1.0):
    P = load_photo(photo, 3000, recover); H, W = P.shape[:2]; px = 36000/max(H, W); F = Material(film, 0, "film"); pid = F.p["default_print"]; K = Material(pid, 0, "print") if pid else None
    r = 260; cx, cy = int(np.clip(x*W, r, W-r-1)), int(np.clip(y*H, r, H-r-1)); hn = latent(F, expose(F, P[cy-r:cy+r, cx-r:cx+r]), px)
    S, gap = 560, 16; tiles = []; rng = np.random.default_rng(3); bal = balance(F, K) if K else None
    def at(size): o = r*px-size/2; return lambda i, u, v: map_coordinates(hn[..., i], [(v+o)/px-.5, (u+o)/px-.5], order=1, mode="nearest")
    def picture(E, L, size, cell, step):
        n = int(size/cell)//step*step; u = (np.arange(n)+.5)*cell; X, Y = np.meshgrid(u, u); f = at(size); d = [E.dye(i, f(i, X, Y), rng) for i in range(F.n)]
        v = L.through(d).reshape(n//step, step, n//step, step, -1).mean((1, 3)).astype(float); return d, Image.fromarray((output(view(K, K.neutral(np.log10(v/L.ref)+bal)) if K else v/L.white*WD50)*255+.5).astype(np.uint8)).resize((S, S), Image.BICUBIC)
    whole = Image.fromarray(render(load_photo(photo, 900, recover), film)); k = S/max(whole.size); whole = whole.resize((round(whole.width*k), round(whole.height*k)), Image.LANCZOS)
    d = ImageDraw.Draw(whole); q = max(5, 600/36000*S/2); mx, my = cx/W*whole.width, cy/H*whole.height; d.rectangle([mx-q, my-q, mx+q, my+q], outline="white", width=2); tiles.append(("The photo", whole))
    E, L = Emulsion(F, 1.0), Light(F, K); tiles.append(("600 um wide: the print", picture(E, L, 600., 1.0, 2)[1])); fine = Emulsion(F, .25, E.more); tiles.append(("90 um wide: the print", picture(fine, L, 90., .25, 1)[1]))
    size = 30.0; groups = [(i, *g) for i in range(F.n) for g in crystals_in(F, E, i, size, at(size), rng)]
    top, side = Image.new("RGB", (S*2, S*2), (10, 10, 12)), Image.new("RGB", (S*2, S*2), (10, 10, 12)); dt, ds = ImageDraw.Draw(top), ImageDraw.Draw(side); z = S*2/size; thick = "thick crystals" in F.p["sources"].get("crystals", "")
    for i, mean, xy, dia, ph, on in sorted(groups, key=lambda t: (-t[0], t[1])):
        c = LIGHT[F.n][i]; lo, hi = DEPTH[F.n][i][0 if mean > COATS[0] else 1 if mean > COATS[1] else 2]; high = rng.uniform(lo, hi, len(xy)); order = np.argsort(on, kind="stable")
        for (u, v), R, o, h in zip(xy[order]*z, dia[order]/2*z, on[order], high[order]):
            faint = tuple(j//4 for j in c); hexa = [(u+R*np.cos(a), v+R*np.sin(a)) for a in np.arange(6)*np.pi/3+u]             # flat AgBr crystals are hexagons
            if i == 0 or F.n == 1: dt.polygon(hexa, fill=c if o else None, outline=c if o else faint)
            if v < z*1.5: w = S*1.75-h*z; t = R if thick else max(1.0, crystals.thickness(2*R/z)/2*z); ds.rectangle([u-R, w-t, u+R, w+t], fill=c if o else faint)      # a 1.5 um thin cut
    n, dev = sum(len(g[2]) for g in groups), sum(g[5].sum() for g in groups)
    tiles += [(f"30 um: the {'blue-sensitive ' if F.n == 3 else ''}crystals from above, filled = developed", top.resize((S, S), Image.LANCZOS)), ("30 um: cut through the film, lens side up", side.resize((S, S), Image.LANCZOS))]
    d, _ = picture(fine, L, size, .25, 1); neg = (10.0**-F.density(np.stack(d, -1))*ILL["D50"])@CMF/(CMF[:, 1]@ILL["D50"]); tiles.append(("30 um: dye clouds on the film", Image.fromarray((output(neg)*255+.5).astype(np.uint8)).resize((S, S), Image.BICUBIC)))
    im = Image.new("RGB", (3*S+4*gap, 2*(S+34)+3*gap), "#f5f5f7"); dr = ImageDraw.Draw(im)
    for k, (t, p) in enumerate(tiles): X, Y = gap+k%3*(S+gap), gap+k//3*(S+34+gap); dr.text((X, Y+4), t, fill="#1d1d1f", font_size=20); im.paste(p, (X+(S-p.width)//2, Y+34+(S-p.height)//2))
    im.save(out); print(f"{out}: {n} crystals in 30 x 30 um, {dev} developed; photons absorbed, middle crystal of each emulsion:", [int(np.median(g[4])) if len(g[4]) else 0 for g in groups])

if __name__ == "__main__":
    ap = argparse.ArgumentParser(); ap.add_argument("photo"); ap.add_argument("film"); ap.add_argument("x", type=float); ap.add_argument("y", type=float); ap.add_argument("out"); ap.add_argument("--recover", type=float, default=1); o = ap.parse_args(); view_at(o.photo, o.film, o.x, o.y, o.out, o.recover)
