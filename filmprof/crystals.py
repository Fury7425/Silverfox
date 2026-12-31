"""Work out the crystals inside a film from its published measurements, using photon physics.

  python crystals.py              check the physics against Kodak's patent films, whose recipes and measurements are both printed
  python crystals.py FILM ...     show the crystals found in these films

The chain, with nothing film-specific in it:
 1. A crystal becomes developable once it has absorbed THRESHOLD photons. Photons arrive at random (Poisson), so a crystal
    of a given size has a known chance of developing at each exposure: big crystals are fast, small ones slow.
 2. The film's measured characteristic curve is therefore a list of crystal sizes. Non-negative least squares reads it off.
 3. The film's measured grain says how many crystals share that density.
 4. Size, count and thickness give the silver per square metre, which is never used as an input: it is the test.
"""
import functools, json, sys
import numpy as np
from scipy.optimize import brentq, least_squares, nnls
from scipy.special import gammainc, ndtr
import colour_sheets as sheets
from common import ROOT, WL, save

APERTURE = np.pi*24**2  # um2, the 48 um spot every published rms figure here was read with
THRESHOLD = 6           # photons. Literature: about 4 (best emulsions) to 13-27 (research tabular AgBr). 6 gives the patent films their measured speed
ABSORB = 0.175          # share of light a dyed flat crystal absorbs at its peak: 15-20 % for one dye layer (IS&T AgX 2004, antenna dye paper)
ABSORB_THICK = 0.30     # [inferred] thick crystals show about 4 dyed faces to the light, flat ones 2
SPREAD = 0.30           # size variation of one emulsion; tabular emulsions are specified below 30 % (US 4,439,520)
EXHAUST_MAX = 4.0
DYE_LAW = 0.9           # dye per crystal goes with size to this power: average over the recipes in check()
EXHAUST = 1.0           # c below: with the recipes' own crystal counts it gives three of the four red and green layers in check() their measured grain within 15 %
AG = 6.47*107.87/189.6  # g/cm3 of silver in AgBr with 4 % iodide
SIZES = np.geomspace(0.05, 6.0, 20)            # um, as the speed suggests
SILVER_MAX = 10.0       # g/m2 [inferred] a third above the richest printed recipe. A film whose grain asks for more gets stronger coupler exhaustion instead
REAL = 0.2, 4.0         # [inferred] limits of the crystals themselves. Slower or faster ones are taken as these sizes, made less or more sensitive. The patent family runs from 0.55 to 3.6
COLOURS = ("blue", "green", "red")
def status(F): return "A" if F.rev else "M"
def seen(F, a): return sheets.density(F.density(a), status(F))                   # blue, green, red density for dye amounts a, as a densitometer reads them
def gains(F, a=None):
    """Blue, green, red density (rows) gained per unit of each layer's dye, at dye amounts a (mid grey if not given)."""
    return sheets.slopes(F.density(F.dye(F.neutral(np.full(3, F.h0))) if a is None else a), F.d, status(F))
PATENT = json.loads((ROOT/"sources/emulsions/us6696232.json").read_text("utf-8"))
MEASURED = json.loads((ROOT/"sources/digitised/colour_image_structure.json").read_text("utf-8"))

# ---- one crystal
_X = np.linspace(-3.2, 3.2, 65); _W = np.exp(-_X**2/2); _W /= _W.sum(); LN_SPREAD = np.sqrt(np.log(1+SPREAD**2))
def thickness(d): return np.interp(d, (0.05, 0.55, 0.66, 1.2, 2.6), (0.04, 0.08, 0.12, 0.125, 0.13))       # um, patent Tables I-V
def area(d): return np.pi/4*d*d*(1+SPREAD**2)
def volume(d, thick=False): return np.pi/6*d**3*(1+SPREAD**2)**3 if thick else area(d)*thickness(d)
def silver(n, d, thick=False): return float((n*volume(d, thick)).sum()*AG)     # g/m2
def developed(photons):
    """Chance that a crystal develops; photons = mean number absorbed by the average crystal of its emulsion."""
    a = np.exp(2*LN_SPREAD*_X); return gammainc(THRESHOLD, np.multiply.outer(photons, a/(a*_W).sum()))@_W
_l = np.linspace(-1, 2.5, 701); CENTRE, WIDTH = map(float, least_squares(lambda p: ndtr((_l-p[0])/p[1])-developed(10**_l), (0.8, 0.3)).x)
FIT_ERROR = float(np.abs(ndtr((_l-CENTRE)/WIDTH)-developed(10**_l)).max())     # the engine stores this curve as a normal CDF

# ---- light
def photon_flux(light):
    """Photons per um2 per nm in one lux-second of this light."""
    from reference import CMF
    return light*WL*1e-9/(6.62607e-34*2.99792e8)*1e-12/(683*(light*CMF[:, 1]).sum()*5)
def capture(sens_energy, light, thick=False):
    """Photons absorbed per um2 of crystal per lux-second, from the film's own sensitivity curve."""
    q = sens_energy/WL; return float((photon_flux(light)*q/q.max()).sum()*5*(ABSORB_THICK if thick else ABSORB))
def self_absorption(sens_energy, light, thick=False):
    """What one crystal takes from the light its neighbours below could use: the absorbed share averaged over the wavelengths they absorb."""
    q = sens_energy/WL; q = q/q.max(); w = photon_flux(light)*q; return float((w*q).sum()/w.sum())*(ABSORB_THICK if thick else ABSORB)
def shading(n, d, absorb):
    """Mean light inside each sublayer, large crystals on top, as a share of what enters the layer."""
    t = -np.asarray(n)*area(np.asarray(d))*np.log(1-absorb); above = np.r_[0, np.cumsum(t)[:-1]]
    return np.exp(-above)*np.where(t > 1e-9, -np.expm1(-t)/np.maximum(t, 1e-9), 1)

def noise(q, f, n, c, fog):
    """Variance of dye over the 48 um spot. f: development made by light, 0 to 1. fog: share of crystals that develop without light.

    Developed crystals sit at random, and the oxidised developer around each uses up coupler that its neighbours then lack:
    dye = full (1 - exp(-c g)) / (1 - exp(-c)) for a developed share g. c is the exhaustion: 0 for a silver image, about 1 for colour."""
    c = max(c, 1e-3); k = -np.expm1(-c); base = -np.expm1(-c*fog)/k; left = 1-(base+(1-base)*f)*k
    return ((q/(1-base)*c/k*left)**2*(-np.log(left)/c)/n).sum(-1)/APERTURE

def read_sizes(h, p, cap, n_of, absorb):
    """Crystal sizes (large to small), dye amounts and log-exposure centres (lux-seconds) that reproduce the curve p(h)."""
    d = SIZES[::-1]; light = np.ones(len(d))
    for _ in range(15):
        c = CENTRE-np.log10(cap*area(d)*light); B = ndtr((h[:, None]-c)/WIDTH)
        q, _ = nnls(np.r_[B, .03*np.eye(len(d))], np.r_[p, np.zeros(len(d))]); light = .5*light+.5*shading(n_of(np.clip(d, *REAL), q), np.clip(d, *REAL), absorb)
    k = (q > .002*q.sum()) & (c < h[-1]+2*WIDTH); q, _ = nnls(B[:, k], p); ok = q > 1e-3      # crystals so slow that the curve shows under 2 % of them are not measured: their amount would be made up
    return np.clip(d[k][ok], *REAL), q[ok], c[k][ok], float(np.sqrt(np.mean((B[:, k]@q-p)**2)))

# ---- a whole film. Dye per crystal = exp(-a) size^b, so count = dye exp(a) / size^b. Unknowns per layer: a, b, fog, c.
class Film:
    def __init__(s, pid, dev=0, thick=False):
        from reference import Material
        s.F = F = Material(pid, dev, "film"); s.id, s.n, s.thick = pid, F.n, thick; iso = F.p["developments"][dev].get("ei") or F.p["iso"]
        s.mid = 0.0 if F.p["h_mid"] is None else np.log10(14.5/iso)        # Kodak's "Log H Ref" for C-41 films: -1.44 at 400, -1.14 at 200, -1.05 at 160
        s.cap = [capture(F.S[i], F.bal, thick) for i in range(s.n)]; s.own = [self_absorption(F.S[i], F.bal, thick) for i in range(s.n)]; s.h = np.linspace(-2.6, 2.6, 261)+F.h0; s.par = [(2., DYE_LAW, .03, EXHAUST)]*s.n
    def read(s, rounds=1):
        for _ in range(rounds):
            s.lay = [read_sizes(s.h+s.mid, np.interp(s.h, s.F.hh, s.F.P[:, i]), s.cap[i], lambda d, q, p=s.par[i]: q*np.exp(p[0])*d**-p[1], s.own[i]) for i in range(s.n)]
        return s
    def count(s, i):
        if getattr(s, "n_free", None): return s.n_free[i]
        d, q = s.lay[i][:2]; return q*np.exp(s.par[i][0])*d**-s.par[i][1]
    def var(s, h, par=None):
        """Dye variance per layer at log exposures h (film scale)."""
        out = []
        for i, (a, b, fog, c) in enumerate(par or s.par): d, q, at, _ = s.lay[i]; f = ndtr((np.asarray(h)[:, None]+s.mid-at)/WIDTH); out.append(noise(q, 1-f if s.F.rev else f, q*np.exp(a)*d**-b, c, fog))       # slide film: dye comes from the crystals the light left alone
        return np.stack(out, -1)
    def silver(s): return sum(silver(s.count(i), s.lay[i][0], s.thick) for i in range(s.n))
    def per_frame(s): return sum(s.count(i).sum() for i in range(s.n))*.864     # billion in 24 x 36 mm

TRIM = np.round(np.arange(-3, 3.01, .1), 2)    # log exposure from mid grey at which the correction to the published grain curve is stored
def fit_curves(pid):
    """Vision3: rms is published at every exposure, in red, green and blue light."""
    s = Film(pid); R = MEASURED[pid]["rms"]; D, S = (np.array([R[k][c] for c in COLOURS]).T for k in ("density", "rms")); L = np.array(R["logE"], float); cd = seen(s.F, s.F.P)-seen(s.F, np.zeros(3))
    shift = min(np.arange(-4, 1, .02), key=lambda t: sum(((np.interp(L+t, s.F.hh, cd[:, c])-(D[:, c]-D[0, c]))**2).sum() for c in range(3)))
    d = gains(s.F, np.stack([np.interp(L+shift, s.F.hh, q) for q in s.F.P.T], 1))**2; mixed = lambda V: np.einsum("li,lci->lc", V, d)      # variance of each density from the variance of each dye, at every exposure
    w = np.sqrt(10/len(L))/.1; prior = np.tile([0, DYE_LAW, .03, EXHAUST], 3); tight = np.tile([0, 2.5, 25, 1], 3); x = np.tile([2., DYE_LAW, .03, EXHAUST], 3)
    group = lambda x: [tuple(x[4*i:4*i+4]) for i in range(3)]
    for _ in range(10):
        s.par = group(x); s.read()
        ag = lambda x: sum(silver(q*np.exp(p[0])*d**-p[1], d) for (d, q, *_), p in zip(s.lay, group(x)))
        x = least_squares(lambda x: np.r_[5*max(0, np.log(ag(x)/SILVER_MAX)), w*(.5*np.log(mixed(s.var(L+shift, group(x))))-np.log(S)).ravel(), (x-prior)*tight], x, bounds=(np.tile([-4, 0, 0, 0], 3), np.tile([9, 3.5, .2, EXHAUST_MAX], 3))).x
    s.par = group(x); s.read()
    # Then a count of its own for every crystal size, kept near the law and near realistic silver ...
    n0 = [np.log(s.count(i)) for i in range(3)]; k = np.cumsum([0]+[len(n) for n in n0]); f = [ndtr(((L+shift)[:, None]+s.mid-s.lay[i][2])/WIDTH) for i in range(3)]; N = lambda x, i: np.exp(x[k[i]:k[i+1]])
    var = lambda x: np.stack([noise(s.lay[i][1], f[i], N(x, i), x[k[3]+i], x[k[3]+3+i]) for i in range(3)], -1)
    def off(x):
        bend = np.concatenate([np.diff(x[k[i]:k[i+1]]-n0[i]) for i in range(3)]); ag = sum(silver(N(x, i), s.lay[i][0]) for i in range(3))
        return np.r_[(.5*np.log(mixed(var(x)))-np.log(S)).ravel()*np.sqrt(10/len(L))/.03, .15*bend, .05*(x[:k[3]]-np.concatenate(n0)), 15*max(0, np.log(ag/SILVER_MAX))]
    lo, hi = np.r_[np.full(k[3], -9), [0]*6], np.r_[np.full(k[3], 6), [EXHAUST_MAX]*3, [.2]*3]; x = least_squares(off, np.clip(np.r_[np.concatenate(n0), [p[3] for p in s.par], [p[2] for p in s.par]], lo+1e-6, hi-1e-6), bounds=(lo, hi)).x
    s.n_free = [N(x, i) for i in range(3)]; s.par = [(*p[:2], float(x[k[3]+3+i]), float(x[k[3]+i])) for i, p in enumerate(s.par)]; V = var(x); s.error = np.sqrt(np.mean((.5*np.log(mixed(V))-np.log(S))**2, 0))
    # ... and what is still missing to the published curve becomes a factor on the variance at each exposure: how much dye the crystals developing just there leave.
    want = np.array([nnls(np.r_[d[j], 1e-3*np.diag(1/V[j])*V[j].mean()], np.r_[S[j]**2, 1e-3*np.full(3, V[j].mean())])[0] for j in range(len(L))]); s.trim = [np.interp(TRIM, L+shift, np.clip(want[:, i]/V[:, i], .3, 3)) for i in range(3)]; return s

@functools.lru_cache(None)
def vision3(): return {f: fit_curves(f) for f in ("kodak_vision3_50d", "kodak_vision3_200t", "kodak_vision3_250d", "kodak_vision3_500t")}

def visual_weight(F, a):
    """How far visual density moves per unit of each dye, and the visual density itself, for dye amounts a."""
    from reference import CMF, ILL
    V = CMF[:, 1]*ILL["D50"]; T = V*10**-F.density(a); return (T*F.d).sum(1)/T.sum(), -np.log10(T.sum()/V.sum())

ADVANTIX_400 = 53-22*np.log2(6.5/4.4)          # its Print Grain Index (Kodak E-7003: 53 at 6.5x) brought to 4.4x with the 22 points per doubling of the Portra sheets
def visual_rms(s, at, above):
    """Model rms in visual density where the film has visual density `at` (above its minimum if `above`)."""
    F, h = s.F, s.F.hh[::10]; W, DV = map(np.array, zip(*(visual_weight(F, x) for x in F.dye(F.P[::10])))); o = np.argsort(DV)
    return float(np.sqrt(np.interp(np.interp(at+(DV.min() if above else 0), DV[o], h[o]), h, (s.var(h)*W**2).sum(1))))
def excess(s):
    """log(model variance / published variance) per layer, for a film with a single grain figure."""
    m = MEASURED.get(s.id, {}); F = s.F; pgi = MEASURED["pgi_at_4.4x"].get(s.id)
    if pgi is None: return np.full(3, 2*np.log(visual_rms(s, 1.0, "above" in m["rms_at"])/m["rms_visual"]))
    # graininess = 80 log10(rms) + constant (Kodak, US 5,629,769), anchored on Advantix 400's measured rms
    P = PATENT["samples"]["105"]; d = gains(F); cd = seen(F, F.P); goal = np.array(P["rms"])*10**((pgi-ADVANTIX_400)/80); V = s.var(F.hh)
    return 2*np.log(np.array([np.sqrt(np.interp(np.interp(P["density"][c], cd[:, c], F.hh), F.hh, V@d[c]**2)) for c in range(3)])/goal)
def settle(s, excess):
    """Scale the crystal counts until the grain matches. At SILVER_MAX raise the exhaustion instead; if even that is not enough, the measured grain wins and silver goes up."""
    low = np.array([p[3] for p in s.par]); c, a, top = low.copy(), np.array([p[0] for p in s.par]), SILVER_MAX
    for _ in range(60):
        s.read(); e = np.clip(excess(s), -1, 1)*np.ones(s.n); need = s.silver()*np.exp(e.mean())
        if need > top or (c > low+1e-6).any(): c = np.clip(c+.8*e, low, EXHAUST_MAX)
        if (c >= EXHAUST_MAX-1e-6).all() and e.mean() > 0: top = min(top*1.05, 2*SILVER_MAX)
        a = a+.5*(e-max(np.log(need/top), 0)); s.par = [(x, p[1], p[2], float(y)) for x, p, y in zip(a, s.par, c)]
        if np.abs(e).max() < .01: break
    s.read(); s.miss = float(np.exp(np.mean(excess(s))/2)); return s

def calibrate(s, base):
    """Give film s the dye-per-crystal law of the recipes and the fog of the Vision3 films, then scale the counts to its own published grain.
    Portra and Ektar use Vision3 technology, so they get its exhaustion; older films get the patent films'."""
    new = s.id.startswith(("kodak_portra", "kodak_ektar")); s.par = [(2., DYE_LAW, 0. if s.F.rev else np.mean([v.par[i][2] for v in base]), np.mean([v.par[i][3] for v in base]) if new else EXHAUST) for i in range(3)]; return settle(s, excess)

def fit_silver(pid, dev, thick, rms, dye_image=False):
    """Black-and-white film: one published rms figure at density 1.0. Opacity of a developed crystal goes with its silver; no couplers to run out (c = 0)."""
    s = Film(pid, dev, thick); s.par = [(1., 2., .02, EXHAUST if dye_image else 0.)]
    return settle(s, lambda s: np.log(s.var(np.array([np.interp(1.0, s.F.P[:, 0], s.F.hh)]))[0]/rms**2))

# ---- sharpness
RATIO = np.mean([PATENT["samples"][k]["gamma_ratio"] for k in ("101", "105")], 0)      # contrast of one colour alone over contrast in white light, two conventional Kodak negative films
NATURAL = np.array([[0, .047, .330], [.382, 0, .149], [0, 0, 0]])      # row: layer held back; column: by which; blue, green, red. Contrast lost, as a share.
# Fitted to the measured print of a ColorChecker shot on Vision 500T (US 5,985,529, figure 4; chart.py), with the print's grey at Kodak's laboratory aim: a*b* error 4.5, and 5.1 on patches left out of the fit. No interaction at all: 13
VIVID = ("kodak_gold_200", "kodak_ultramax_400", "kodak_ektar_100", "fujifilm_c200", "fujifilm_xtra_400")      # [inferred] consumer films and Ektar behave like the two measured consumer films; Portra, Pro 400H and cinema films, made for natural colour, like Vision 500T
EKTAR_VIVID = 1.3      # [estimate] Kodak E-4046: "high saturation and ultra-vivid color"; with the consumer films' strength alone Ektar came out no more saturated than Portra 400
def interaction(F, slide):
    """Matrix of layer interaction. Slide films have nothing published: the old estimate, 0.15 at a contrast of 0.62."""
    h = np.linspace(-.4, .4, 41)+F.h0; g = np.array([np.polyfit(h, np.interp(h, F.hh, F.P[:, i]), 1)[0] for i in range(3)]); d = gains(F)
    if slide: return np.full((3, 3), round(min(.15, .15*.62/np.gradient(F.P, F.hh, axis=0).max(0).mean()), 4)), g
    if F.p["id"] not in VIVID: return NATURAL/g, g
    vivid = EKTAR_VIVID if F.p["id"] == "kodak_ektar_100" else 1.0
    O = 1-np.diag(d)*g/(RATIO*(d@g)); share = NATURAL/np.maximum(NATURAL.sum(1, keepdims=True), 1e-9); share[2] = 0, 1, 0      # their measured strength, shared between layers as in Vision 500T. Its red layer is not held back; theirs slightly: taken as by its neighbour
    return vivid*share*np.maximum(O, 0)[:, None]/g, g

# ---- halation: light that passes all layers, reflects at the back of the base and comes up again
GREY_SILVER = np.array([.39, .33, .33])/.269     # density per g/m2 of grey antihalation silver in blue, green, red light (US 5,318,885)
AH_SILVER = .129                                 # g/m2, mean of samples 101 and 106 of US 6,696,232 (consumer films)
AH_SILVER_STRONG = .25                           # [estimate] g/m2 for every colour still film. Fuji's data sheets draw the same antihalation layer in consumer (Fujifilm 200,
                                                 # Superia 400) and professional films (Pro 400H, Velvia 100F); Kodak's sheets are silent. Chosen so the halo is about a
                                                 # third of the patent films', since reviews give the red glow to CineStill-type film only
BACKING_SOURCE = {"kodak_verita_200d": "an anti-halation undercoat (Kodak's Verita 200D technical information), taken as rem-jet, which Kodak says it controls halation better than",
                  "kodak_kodachrome_64": "rem-jet backing, removed in K-14; reflection assumed 1 %"}
REMJET_SOURCE = "rem-jet reflection assumed 1 %; Kodak is replacing rem-jet with an anti-halation undercoat that it says controls halation better"
AH_SOURCE = "with an antihalation layer under the emulsion (drawn in Fujifilm's data sheets; grey silver bleached in processing, per Kodak's patents): grey silver estimated at 0.25 g/m2, twice the samples of US 6,696,232"
STRONG_AH = ("kodak_portra_160", "kodak_portra_400", "kodak_portra_800", "kodak_ektar_100", "fujifilm_pro_400h", "fujifilm_provia_100f", "fujifilm_velvia_100", "kodak_ektachrome_100",
             "kodak_gold_200", "kodak_ultramax_400", "fujifilm_c200", "fujifilm_xtra_400")
BACKSCATTER = .87                                # [inferred] share of light one colour's layers let through forwards; undeveloped film reflects about a third of the light
YELLOW_FILTER = 1.0                              # [inferred] density of the filter layer under the blue layers in blue light
def halation(s, backing):
    """Light from below relative to light from above for each layer, and the density the halo passes. The shape of the halo is halo_light() in reference.py.
    backing: 'silver' (antihalation layer), 'strong' (thicker antihalation layer), 'remjet', 'none', or the density of a tinted base.

    Of the light a layer receives, part passes it and the layers below, returns from the back of the base, and passes the same layers upwards.
    Why the glow is red: blue light stops at the yellow filter. Green light crosses the orange mask twice, because the coupler that carries the mask's magenta part
    sits in the red layers below. The halos of one CineStill 800T photo agree: where red is 165, green is 38; here 36 to 55, and 150 without the mask."""
    from reference import EMULSION, back
    F, n = s.F, s.n; q = F.S/WL; q = q/q.max(1, keepdims=True); flux = photon_flux(F.bal); t = np.linspace(0, np.pi/2, 4001)[1:-1]; out = []
    tau = np.array([-(s.count(j)*area(s.lay[j][0])).sum()*np.log(1-(ABSORB_THICK if s.thick else ABSORB)*q[j]) for j in range(n)])
    for i in range(n):
        D = 0. if backing in ("none", "remjet") else AH_SILVER*GREY_SILVER[i] if backing == "silver" else AH_SILVER_STRONG*GREY_SILVER[i] if backing == "strong" else backing
        if n == 3 and i == 1 and not F.rev: m = np.clip(F.dmin-F.dmin[(WL >= 620) & (WL <= 700)].min(), 0, None); D += float((flux*q[1]*m).sum()/(flux*q[1]).sum())
        rho = np.trapezoid(back(t, F.p["base"]["index"], D, "remjet" if backing == "remjet" else "air")*np.sin(2*t), t); rho = rho/(1-EMULSION*rho)
        w = flux*q[i]; through = np.exp(-tau[i]-2*tau[i+1:].sum(0))*BACKSCATTER**(2*(n-1-i)+1)*(10**(-2*YELLOW_FILTER) if n == 3 and i == 0 else 1)
        out.append((float((w*through).sum()/w.sum()*rho), float(D)))
    return out
def set_halation(p, s, backing):
    for l, (v, D) in zip(p["layers"], halation(s, backing)): l["halation"], l["back_density"] = round(v, 5), round(D, 4)
    p["base"]["backing"] = "remjet" if backing == "remjet" else "air"

CYCLES = [2.5, 3.2, 4, 5, 6, 7.5, 9, 11, 13, 15.5, 18, 21, 24, 28, 32, 36, 40, 45, 50, 55, 60, 65, 70, 75, 80]
gauss = lambda s: np.exp(-2*np.pi**2*(s*1e-3*np.array(CYCLES))**2)
def physical(solve, spreads=np.geomspace(5, 120, 40), shares=np.linspace(0, 1, 21)):
    """Choose how far the inhibitor wanders and how much of it, so that the layers themselves only ever blur: MTF at most 1 and falling.
    solve(c): layer MTFs (layers x frequencies) for an inhibitor transfer c. Returns layer MTFs, spread, share."""
    from scipy.optimize import isotonic_regression
    best = None
    for sc in spreads:
        for w in shares:
            s = solve(w*gauss(sc)+1-w); bad = (np.maximum(s-1, 0)**2).sum()+3*(np.maximum(np.diff(s, axis=1), 0)**2).sum()+1e-5*(w-.5)**2
            if best is None or bad < best[0]: best = (bad, s, sc, w)
    return np.array([np.minimum(isotonic_regression(r, increasing=False).x, 1) for r in best[1]]), float(best[2]), float(best[3])
def layers_out(S, c, M, g):
    """Contrast of every layer after the layers held each other back, as a share of its contrast in large areas."""
    return (S-c*((M*g)@S))/(1-M@g)[:, None]
@functools.lru_cache(None)
def sharpness(pid, slide=False):
    """Layer MTFs that reproduce the published red, green and blue curves exactly, as far as layers that only blur can. Returns them, inhibitor spread and share."""
    from reference import Material
    F = Material(pid, 0, "film"); M, g = interaction(F, slide); m = MEASURED[pid]["mtf"]; d = gains(F)
    T = np.array([np.interp(CYCLES, m["frequency"], np.array(m[c])/m[c][0]) for c in COLOURS]); L = np.linalg.solve(d*g/(d@g)[:, None], T); K = M@g
    return physical(lambda c: np.stack([np.linalg.solve(np.eye(3)-c[k]*(M*g), (1-K)*L[:, k]) for k in range(len(c))], 1))
def sharpness_like(pid, donor, slide=False):
    """Only a visual curve (Fuji) or none: the donor's layers, all changed by the same factor at each frequency so that together they give the curve.
    Fuji's curves level off at 108-127 %, not 100, at the lowest frequencies; they are divided by that level."""
    from reference import Material
    S, sc, w = sharpness(donor, slide); m = MEASURED.get(pid, {}).get("mtf")
    if not m: return S, sc, w
    F = Material(pid, 0, "film"); M, g = interaction(F, slide); T = np.interp(CYCLES, m["frequency"], np.array(m["visual"])/np.mean(m["visual"][:3])); v = visual_weight(F, F.dye(F.neutral(np.full(3, F.h0))))[0]*g; v /= v.sum()
    top = m["frequency"][-1]; T = np.where(np.array(CYCLES) > top, np.interp(top, CYCLES, T)*(v@S)/np.interp(top, CYCLES, v@S), T)        # beyond the sheet's last point, the donor's fall
    return physical(lambda c: S*(T/(v@layers_out(S, c, M, g))))
def silver_sharpness(F, f, t):
    """One layer, one curve. The weakest inhibition that explains the curve's rise above 100 % is taken. Returns layer MTF, inhibition, spread."""
    T = np.interp(CYCLES, f, t/t[:3].mean()); g = np.polyfit(F.hh[(F.P[:, 0] > .3) & (F.P[:, 0] < 1.2)], F.P[(F.P[:, 0] > .3) & (F.P[:, 0] < 1.2), 0], 1)[0]; best = None
    for K in np.arange(0, .61, .02):
        S, sc, w = physical(lambda c: (T*(1-K)/(1-K*c))[None], shares=(1.,)); e = np.sqrt(np.mean((S[0]*(1-K*gauss(sc))/(1-K)-T)**2))
        if best is None or e < best[0]-1e-3: best = (e, S, K/g, sc)
    return best[1:]
def model_mtf(F, f, visual=False):
    """MTF of a finished profile at frequencies f: columns blue, green, red light, or one visual (silver) column."""
    h = np.linspace(-.4, .4, 41)+F.h0; g = np.array([np.polyfit(h, np.interp(h, F.hh, F.P[:, i]), 1)[0] for i in range(F.n)]); at = lambda y: np.array([np.interp(f, CYCLES, r) for r in np.atleast_2d(y)])
    if F.n == 1: k = (F.P[:, 0] > .3) & (F.P[:, 0] < 1.2); g = np.polyfit(F.hh[k], F.P[k, 0], 1)[:1]
    out = at(layers_out(np.array([l["mtf"] for l in F.p["layers"]]), F.spread*gauss(F.p["coupling"]["sigma_um"])+1-F.spread, F.M, g))
    if F.n == 1: return out.T
    d = gains(F)
    if visual: w = visual_weight(F, F.dye(F.neutral(np.full(3, F.h0))))[0]*g; return (out.T@(w/w.sum()))[:, None]
    return ((d*g)@out/(d@g)[:, None]).T
def rms_error(pid):
    """Vision3: rms distance of the finished profile's grain from the published curves over all exposures, all three colours."""
    from reference import Material
    F = Material(pid, 0, "film"); R = MEASURED[pid]["rms"]; D, S = (np.array([R[k][c] for c in COLOURS]).T for k in ("density", "rms")); L = np.array(R["logE"], float); cd = seen(F, F.P)-seen(F, np.zeros(3))
    t = min(np.arange(-4, 1, .02), key=lambda t: sum(((np.interp(L+t, F.hh, cd[:, c])-(D[:, c]-D[0, c]))**2).sum() for c in range(3)))
    V = np.stack([F.grain_var(i, F.dev(i, L+t)/F.sub[i][:, 0], L+t) for i in range(3)], 1)/APERTURE; d = gains(F, np.stack([np.interp(L+t, F.hh, q) for q in F.P.T], 1))**2
    return float(np.sqrt(np.mean((.5*np.log(np.einsum("li,lci->lc", V, d))-np.log(S))**2)))

# ---- write it into the profile
DONOR = {"kodak_gold_200": "kodak_ektar_100", "kodak_ultramax_400": "kodak_ektar_100", "kodak_verita_200d": "kodak_vision3_250d", "kodak_kodachrome_64": "kodak_ektachrome_100",
         "fujifilm_velvia_100": "kodak_ektachrome_100", "fujifilm_provia_100f": "kodak_ektachrome_100", "fujifilm_pro_400h": "kodak_portra_400", "fujifilm_xtra_400": "kodak_ektar_100", "fujifilm_c200": "kodak_ektar_100"}
MEASURED["kodak_kodachrome_64"] = {"rms_visual": .010, "rms_at": "density 1.0", "rms_source": "10, the figure commonly quoted from Kodak E-88; the sheet itself was not found, so not confirmed"}
def sublayers(s):
    return {"layers": [{"sublayers": [{"amount": round(float(q), 4), "center": round(float(c-s.mid), 4), "width": round(WIDTH, 4), "grains_per_um2": round(float(n), 4), "diameter_um": round(float(d), 3)} for d, q, c, n in zip(*s.lay[i][:3], s.count(i))],
                        "fog": round(float(s.par[i][2]), 4), "exhaustion": round(float(s.par[i][3]), 3), **({"grain_trim": [round(float(v), 3) for v in s.trim[i]]} if hasattr(s, "trim") else {})} for i in range(s.n)]}
def report(s, extra=""):
    print(f"{s.id:24s} crystals {min(l[0].min() for l in s.lay):.2f}-{max(l[0].max() for l in s.lay):.2f} um, {s.per_frame():5.1f} bn per frame, silver {s.silver():5.2f} g/m2, curve error {max(l[3] for l in s.lay):.3f}, rms {getattr(s, 'miss', 1):.2f} x published, c {'/'.join(f'{p[3]:.1f}' for p in s.par)}, b {'/'.join(f'{p[1]:.1f}' for p in s.par)}{', rms curves off by '+'/'.join(f'{100*e:.0f}' for e in s.error)+' %' if hasattr(s, 'error') else ''}{extra}")
def write(p, fits, sources):
    for d, s in zip(p["developments"], fits): d.update(sublayers(s))
    p["grain"] = {}; p["sources"] |= sources; save("film", p)

def colour(pid):
    f = ROOT/"profiles/film"/f"{pid}.json"; p = json.loads(f.read_text("utf-8")); slide = p["polarity"] == "reversal"; m = MEASURED.get(pid, {})
    S, spread, share = sharpness(pid, slide) if pid not in DONOR else sharpness_like(pid, DONOR[pid], slide); V = vision3(); fits = []
    for n in range(len(p["developments"])):
        if pid in V: s = V[pid]
        else:
            s = Film(pid, n)
            if pid == "kodak_verita_200d": s.par = V["kodak_vision3_250d"].par; s.read(3)
            elif n: s.par = fits[0].par; s.read(3)                      # pushed: the same crystals' law with the pushed curve
            else: calibrate(s, V.values())
        fits.append(s)
    from reference import Material
    M, _ = interaction(Material(pid, 0, "film"), slide); p["coupling"] = {"matrix": [[round(float(v), 4) for v in r] for r in M], "sigma_um": round(spread, 1), "spread": round(share, 3)}
    p["mtf_cycles"] = CYCLES
    for l, r in zip(p["layers"], S): l["mtf"] = [round(float(v), 4) for v in r]
    set_halation(p, fits[0], "remjet" if p["process"] in ("ECN-2", "K-14") else "strong" if pid in STRONG_AH else "silver")
    pgi = MEASURED["pgi_at_4.4x"].get(pid)
    grain = (m["rms_source"] if "rms" in m or "rms_visual" in m else f"Print Grain Index {pgi}, put on the rms scale with US 5,629,769 and the measured Advantix 400 of US 6,696,232" if pgi else "borrowed from Vision3 250D")
    sharp = m["mtf_source"] if pid not in DONOR else (m["mtf_source"]+"; split between layers as in "+DONOR[pid] if "mtf" in m else "borrowed from "+DONOR[pid])
    p["sources"].pop("interaction, scatter, halation, grain", None)
    write(p, fits, {"grain": grain, "sharpness": sharp, "crystals": "inferred: sizes from the published curve at 6 photons per crystal, counts from the grain, thickness from US 6,696,232",
                    "interaction": "estimate" if slide else ("strength measured on two consumer films in US 6,696,232, times 1.3 as an estimate for Kodak's \"ultra-vivid color\" (E-4046), " if pid == "kodak_ektar_100" else "strength measured on two consumer films in US 6,696,232, ")+"split between layers as in Vision 500T (US 5,985,529)" if pid in VIVID else "fitted to a measured ColorChecker print from Vision 500T, US 5,985,529",
                    "halation": "calculated from the crystals' light absorption and the base reflection, "+(BACKING_SOURCE.get(pid, REMJET_SOURCE) if p["process"] in ("ECN-2", "K-14") else AH_SOURCE if pid in STRONG_AH else "with grey antihalation silver as in US 6,696,232 and 5,318,885"), "dye cloud size": "starting estimate"})
    report(fits[0]); return fits[0]

def silver_film(pid, thick, rms, dye_image=False):
    p = json.loads((ROOT/"profiles/film"/f"{pid}.json").read_text("utf-8")); fits = [fit_silver(pid, n, thick, rms, dye_image) for n in range(len(p["developments"]))]
    tint = p["dmin"][0]-.05 if p["dmin"][0] > .2 else .23      # sheets drawn without the base: the tint of the three Ilford films that show it
    set_halation(p, fits[0], tint)
    write(p, fits, {"halation": f"calculated from the crystals' light absorption and a base tint of {tint:.2f}, read from the film's minimum density", "crystals": f"inferred: {'thick' if thick else 'flat'} crystals, sizes from the published curve at 6 photons per crystal, counts from the grain"}); report(fits[0])

def check():
    from reference import ILL
    H = np.linspace(-4.5, 1.5, 1201); rows, us, law = [], [], []
    print(f"one crystal: half developed at {10**CENTRE:.1f} photons absorbed, width {WIDTH:.2f} log exposure, normal-curve error {FIT_ERROR:.3f}")
    for s in ("101", "106"):
        S = PATENT["samples"][s]; total = 0
        for ci, col in enumerate(COLOURS):
            pk, fw = PATENT["absorption"][col]; band = np.exp(-4*np.log(2)*((WL-pk)/fw)**2); cap, own = capture(band*WL, ILL["D55"]), self_absorption(band*WL, ILL["D55"]); n, d, q, k = [], [], [], []
            for em, coupler, _ in S["layers"][col]:
                for e, ag in sorted(em.items(), key=lambda t: -PATENT["emulsions"][t[0]][0]):
                    size, t, _ = PATENT["emulsions"][e]; n.append(ag/((area(size)*t if t else volume(size, True))*AG)); d.append(size); q.append(ag/sum(em.values())*coupler); k.append(1 if t else ABSORB_THICK/ABSORB); total += ag
            n, d, q, k = map(np.array, (n, d, q, k)); g = developed(10**H[:, None]*cap*k*area(d)*shading(n, d, own)); f = np.expm1(-EXHAUST*g)/np.expm1(-EXHAUST); y = f@q
            slope = lambda v: (np.interp(np.interp(.15, v*y, H)+.9, H, v*y)-.15)/.9
            q = q*brentq(lambda v: slope(v)-S["gamma"][ci], .2, 60); h15 = np.interp(.15, f@q, H); want = 1-S["speed_point"][ci]/100; r = 1000*np.sqrt(noise(q, f[np.argmin(abs(H+1.5))], n, EXHAUST, 0))
            print(f"  sample {s} {col:5s}: speed point {h15:.2f} (measured {want:.2f}), rms x1000 {r:.1f} (measured {1000*S['rms'][ci]:.0f})"+("   <- thick crystals, the model misses these" if ci == 0 else ""))
            if ci: rows.append(h15-want); law.append(np.polyfit(np.log(d), np.log(q/n), 1, w=np.sqrt(q))[0]); us.append(r/1000/S["rms"][ci])
        print(f"  sample {s}: silver {total:.2f} g/m2 (printed recipe)")
    print(f"red and green speed error {np.mean(rows):+.3f} +- {np.std(rows):.3f} log exposure (0.3 is one stop)"); print("red and green rms, model over measured:", np.round(us, 2)); print("dye per crystal ~ size to the power:", np.round(law, 2), "mean", np.mean(law).round(2)); assert abs(np.mean(rows)) < .1 and np.abs(rows).max() < .2 and np.median(us) < 1.2

if __name__ == "__main__":
    if len(sys.argv) == 1: check()
    for pid in sys.argv[1:]:
        for l in json.loads((ROOT/"profiles/film"/f"{pid}.json").read_text("utf-8"))["developments"][0]["layers"]:
            print(pid, "fog", l["fog"], "exhaustion", l["exhaustion"]); [print(f"   {s['diameter_um']:.2f} um  {s['grains_per_um2']:8.3f} per um2  dye {s['amount']:.3f}") for s in l["sublayers"]]
