import sys; sys.path.insert(0, "tools")
import numpy as np, pdfvec
from PIL import Image
for f,pg,xr in [("ilford_hp5",1,(505,530)),("ilford_fp4",1,(505,530)),("ilford_delta100",1,(500,525)),("ilford_delta400",1,(490,515)),("ilford_delta3200",1,(505,530)),("ilford_panf",1,(505,530)),("ilford_xp2",2,(262,290)),("ilford_mgiv_rc",2,(300,505))]:
    P,T = pdfvec.load(f"sources/sheets/{f}.pdf", pg); h=set()
    for p in P:
        for s in p["pts"]:
            for u,v in zip(s[:-1],s[1:]):
                L=abs(u[0]-v[0])
                if abs(u[1]-v[1])<.05 and L>2.5 and xr[0]<=min(u[0],v[0]) <=xr[1]: h.add((round(float(u[1]),1), round(float(min(u[0],v[0])),1), round(float(L),1)))
    print(f, sorted(h)[:40])
def compose(f, pg, out, k=10):
    pdf=pdfvec.Pdf(open(f"sources/sheets/{f}.pdf","rb").read()); im=[]; pdfvec.draw(pdf,pdf.pages()[pg-1],im)
    b=np.array([[m[2,0],m[2,1],m[2,0]+m[0,0],m[2,1]+m[1,1]] for _,m in im]); x0,y0=b[:,0].min(),b[:,1].min(); x1,y1=b[:,2].max(),b[:,3].max()
    cv=np.full((int((y1-y0)*k)+2,int((x1-x0)*k)+2),255,np.uint8)
    for n,m in im:
        o=pdf.objs[n]; w,h=int(o["Width"]),int(o["Height"]); d=np.frombuffer(pdf.stream(n),np.uint8); c=len(d)//(w*h)
        if c<1: print("skip",n,w,h,len(d),o.get("BitsPerComponent"),o.get("ImageMask")); continue
        d=d[:w*h*c].reshape(h,w,c)[...,0]
        r=np.array(Image.fromarray(d).resize((max(1,round(m[0,0]*k)),max(1,round(m[1,1]*k))),0)); yy,xx=round((y1-m[2,1]-m[1,1])*k),round((m[2,0]-x0)*k)
        t=cv[yy:yy+r.shape[0],xx:xx+r.shape[1]]; t[:]=r[:t.shape[0],:t.shape[1]]
    Image.fromarray(cv).save(out); print(f,"origin x0 %.2f top y1 %.2f"%(x0,y1),cv.shape)
compose("ilford_delta100",4,"work/d100_curve.png",4)
P,T=pdfvec.load("sources/sheets/kodak_tmax400_F-4043.pdf",5); s=" ".join(t[2] for t in T).encode("ascii","replace").decode(); i=s.find("Small Tank Processing"); print(s[i:i+1900])
P,T=pdfvec.load("sources/sheets/kodak_tmax400_F-4043.pdf",3); s=" ".join(t[2] for t in T).encode("ascii","replace").decode(); i=s.find("T-MAX * NR"); print(s[i:i+700])
