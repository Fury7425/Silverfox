import sys; sys.path.insert(0,"filmprof"); import pdfvec, numpy as np
def show(f,pg,box):
    P,T=pdfvec.load(f"sources/sheets/{f}.pdf",pg); x0,y0,x1,y1=box
    print("##",f,pg); V=set();H=set()
    for i,p in enumerate(P):
        if not p["pts"]: continue
        a=np.vstack(p["pts"])
        if not(a[:,0].min()>x0 and a[:,0].max()<x1 and a[:,1].min()>y0 and a[:,1].max()<y1): continue
        if max(map(len,p["pts"]))>20 and not p["fill"]: print("curve",i,a[0].round(1).tolist(),a[-1].round(1).tolist(),"n",len(a))
        for s in p["pts"]:
            for u,v in zip(s[:-1],s[1:]):
                if abs(u[0]-v[0])<.05 and abs(u[1]-v[1])>30: V.add(round(float(u[0]),1))
                if abs(u[1]-v[1])<.05 and abs(u[0]-v[0])>30: H.add(round(float(u[1]),1))
    print(" V",sorted(V)); print(" H",sorted(H)); print(" T",[(round(t[0]),round(t[1]),t[2]) for t in T if x0<t[0]<x1 and y0<t[1]<y1 and len(t[2])<24 and (t[2].strip() in "RGB" or any(c.isdigit() for c in t[2]))])
for a in (("kodak_vision3_500t_H-1-5219t",3,(290,170,600,420)),("kodak_vision3_50d_H-1-5203t",3,(290,170,600,420)),("kodak_vision3_200t_H-1-5213t",3,(290,150,600,400)),
 ("kodak_vision3_50d_H-1-5203t",4,(30,350,300,600)),("kodak_vision3_200t_H-1-5213t",4,(30,350,300,600)),
 ("kodak_portra_400_E-4050",4,(300,260,620,480)),("kodak_portra_160_E-4051",4,(300,260,620,480)),("kodak_portra_800_E-4040",5,(0,260,330,480)),("kodak_ektar_E-4046",4,(300,260,620,480)),("kodak_e100_E-4000",3,(290,400,620,700))):
    show(*a)
