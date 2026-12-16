import sys; sys.path.insert(0,"filmprof")
from reference import *
from scipy.optimize import brentq
D=ILL["D55"]; T={f:Material(f).S[0] for f in ("kodak_tri_x_400","kodak_tmax_100")}
lp=lambda c,w=8: .9/(1+np.exp(-(WL-c)/(w/2)))
fac=lambda S,t: (D@S)/(D@(S*t))
pub={"8":(2,1.5),"15":(2.5,2),"25":(8,8)}
for n,(a,b) in pub.items():
    cuts=[brentq(lambda c: fac(S,lp(c))-v, 400, 650) for S,v in zip(T.values(),(a,b))]; print("No.",n,"cut to match Tri-X / T-MAX 100:",np.round(cuts))
for n,c in (("8",490),("12",515),("15",525),("21",555),("25",600)): print(n,c,[round(float(fac(S,lp(c))),2) for S in T.values()])
bp=lambda a,b,p: p/(1+np.exp(-(WL-a)/6))/(1+np.exp((WL-b)/6))
print("58 published 6/6:",[round(float(fac(S,bp(500,560,.55))),2) for S in T.values()]); print("47 published 6/8:",[round(float(fac(S,bp(400,480,.5))),2) for S in T.values()])
