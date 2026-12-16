import json, sys; sys.path.insert(0,"filmprof")
import numpy as np, glob
from PIL import Image, ImageDraw
from common import WL, curve
im=Image.new("RGB",(1500,1000),"white"); d=ImageDraw.Draw(im); col=["#c00","#06c","#080","#a0a","#c60","#088","#555","#f0a","#0bb","#990"]
D=json.load(open("sources/digitised/ilford_multigrade_iv_rc.json")); P=json.load(open("profiles/print/ilford_multigrade_iv_rc.json"))
T=lambda x,y:(50+x*140, 480-y*200)
for i,v in enumerate(P["developments"]):
    g=v["name"].split()[-1]; x,y=D[g]
    for a,b in zip(x,y): d.point(T(a,b),fill="#bbb"); d.ellipse([T(a,b)[0]-2,T(a,b)[1]-2,T(a,b)[0]+2,T(a,b)[1]+2],outline="#ccc")
    h=np.linspace(0,5,400); p=curve(h,[(s["amount"],s["center"],s["width"]) for s in v["layers"][0]["sublayers"]]); d.line([T(a,b) for a,b in zip(h,p)],fill=col[i],width=2); d.text((700,20+i*22),v["name"],fill=col[i],font_size=20)
for i,f in enumerate(sorted(glob.glob("profiles/film/kodak_t*.json")+glob.glob("profiles/film/ilford*.json"))):
    p=json.load(open(f,encoding="utf-8")); s=np.array(p["layers"][0]["log_sensitivity"]); d.line([(50+(w-380)*3.4,560-v*130) for w,v in zip(WL,s) if v>-3],fill=col[i],width=2); d.text((1200,540+i*24),p["name"],fill=col[i],font_size=20)
for w in range(400,751,50): d.line([(50+(w-380)*3.4,540),(50+(w-380)*3.4,960)],fill="#ddd"); d.text((50+(w-380)*3.4,965),str(w),fill="black",font_size=16)
im.save("work/plots.png")
