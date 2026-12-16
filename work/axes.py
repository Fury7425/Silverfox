import sys; sys.path.insert(0, "tools")
import numpy as np, pdfvec
for f, pg, idx in [("kodak_trix400_F-4017",7,(33,74,75,103,102,104,105)),("kodak_tmax100_F-4016",8,None),("kodak_tmax400_F-4043",7,(88,106,107)),("kodak_tmax400_F-4043",8,(12,13,14,42,43,44)),
  ("ilford_hp5",1,(9,)),("ilford_hp5",5,(122,)),("ilford_fp4",1,(34,)),("ilford_fp4",4,(231,)),("ilford_delta100",1,(33,)),("ilford_delta400",1,(4,)),("ilford_delta400",6,(64,)),
  ("ilford_delta3200",1,(9,)),("ilford_delta3200",6,(20,21,22,23)),("ilford_panf",1,(3,)),("ilford_panf",4,(220,)),("ilford_xp2",2,(1,11)),("ilford_mgiv_rc",2,(26,))]:
    P, T = pdfvec.load(f"sources/sheets/{f}.pdf", pg)
    if idx is None: idx = [i for i,p in enumerate(P) if max(map(len,p["pts"]))>25 and not p["fill"]]
    seen = set()
    for i in idx:
        for s in P[i]["pts"]:
            if len(s) < 10: continue
            lo, hi = s.min(0), s.max(0)
            print(f"{f} p{pg} #{i} n{len(s)} x {lo[0]:.1f}..{hi[0]:.1f} y {lo[1]:.1f}..{hi[1]:.1f} start {s[0].round(1)} end {s[-1].round(1)} dash {P[i]['dash'][:1]}")
        a = np.vstack(P[i]["pts"]); c = (a.min(0)+a.max(0))/2
        V, H = set(), set()
        for p in P:
            for s in p["pts"]:
                for u, v in zip(s[:-1], s[1:]):
                    if abs(u[0]-v[0]) < .05 and abs(u[1]-v[1]) > 2 and abs(u[0]-c[0]) < 130 and min(u[1],v[1])-12 < a[:,1].max() and max(u[1],v[1])+45 > a[:,1].min(): V.add(round(float(u[0]),1))
                    if abs(u[1]-v[1]) < .05 and abs(u[0]-v[0]) > 2 and abs(u[1]-c[1]) < 120 and min(u[0],v[0])-12 < a[:,0].max() and max(u[0],v[0])+45 > a[:,0].min(): H.add(round(float(u[1]),1))
        k = (tuple(sorted(V)), tuple(sorted(H)))
        if k not in seen and len(P) < 600: print("   V", k[0], "\n   H", k[1]); seen.add(k)
