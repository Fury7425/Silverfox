import sys; sys.path.insert(0, "filmprof")
from reference import *
# ColorChecker Classic, nominal sRGB values
CC = dict(zip("darkskin lightskin bluesky foliage blueflower bluishgreen orange purplishblue modred purple yellowgreen orangeyellow blue green red yellow magenta cyan white n8 n65 n5 n35 black".split(),
 [(115,82,68),(194,150,130),(98,122,157),(87,108,67),(133,128,177),(103,189,170),(214,126,44),(80,91,166),(193,90,99),(94,60,108),(157,188,64),(224,163,46),(56,61,150),(70,148,73),(175,54,60),(231,199,31),(187,86,149),(8,133,161),(243,243,242),(200,200,200),(160,160,160),(122,122,121),(85,85,85),(52,52,52)]))
v = np.array(list(CC.values()))/255; lin = np.where(v<=.04045, v/12.92, ((v+.055)/1.055)**2.4); rgb = np.maximum(lin@(np.linalg.inv(R2020)@SRGB).T, 0)
tgt = lab(lin@SRGB.T@adapt(W65, WD50).T, WD50)
hue = lambda L: np.degrees(np.arctan2(L[:,2], L[:,1]))
pick = [1,2,3,7,12,13,14,15,17]
def show(name, film, paper=None, inter=1.0, M=None):
    F = Material(film, 0, "film"); pid = F.p["default_print"] if paper is None else paper; K = Material(pid, 0, "print") if pid else None
    if M is not None: F.M = M
    a = film_dye(F, expose(F, rgb), inter=inter); L = lab(finish(F, K, a, inter=inter), WD50)
    dh = (hue(L)-hue(tgt)+180)%360-180; c = np.hypot(L[:,1],L[:,2])/np.hypot(tgt[:,1],tgt[:,2])
    print(f"{name:34s}", " ".join(f"{dh[i]:+4.0f}/{c[i]:.2f}" for i in pick))
if __name__ == "__main__":
    print(f"{'hue shift / chroma ratio':34s}", " ".join(f"{list(CC)[i][:9]:>9s}" for i in pick))
    for f in ["kodak_portra_400","kodak_gold_200","fujifilm_pro_400h","kodak_vision3_250d"]:
        for i in (0, .5, 1): show(f"{f} inter {i}", f, inter=i)
    show("portra400 on crystal archive", "kodak_portra_400", "fujifilm_crystal_archive_typeii"); show("portra400 on endura premier","kodak_portra_400","kodak_endura_premier")
    for f in ["kodak_ektachrome_100","fujifilm_provia_100f","fujifilm_velvia_100","kodak_kodachrome_64"]: show(f, f)
