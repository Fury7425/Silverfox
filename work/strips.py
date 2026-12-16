import sys; sys.path.insert(0, "tools")
import numpy as np, pdfvec
from PIL import Image
pdf = pdfvec.Pdf(open("sources/sheets/ilford_mgiv_rc.pdf","rb").read()); pg = pdf.pages()[1]; im = []
pdfvec.draw(pdf, pg, im)
print(len(im))
for n, m in im[:6]: print({k: v for k, v in pdf.objs[n].items() if k != "Length"}, m.round(2).tolist(), len(pdf.stream(n)))
b = np.array([[m[2,0], m[2,1], m[2,0]+m[0,0], m[2,1]+m[1,1]] for _, m in im]); print(b.min(0), b.max(0))
k = 10  # px per point
x0, y0, x1, y1 = b[:,0].min(), b[:,1].min(), b[:,2].max(), b[:,3].max()
cv = np.full((int((y1-y0)*k)+2, int((x1-x0)*k)+2, 3), 255, np.uint8)
for n, m in im:
    o = pdf.objs[n]; w, h = int(o["Width"]), int(o["Height"]); d = np.frombuffer(pdf.stream(n), np.uint8)
    if len(d) < w*h*3: continue
    d = d[:w*h*3].reshape(h, w, 3)
    X, Y, W, H = (m[2,0]-x0)*k, (y1-m[2,1]-m[1,1])*k, m[0,0]*k, m[1,1]*k
    r = np.array(Image.fromarray(d).resize((max(1,round(W)), max(1,round(H))), 0)); yy, xx = round(Y), round(X)
    t = cv[yy:yy+r.shape[0], xx:xx+r.shape[1]]; t[:] = r[:t.shape[0], :t.shape[1]]
Image.fromarray(cv).save("work/mgiv_top.png"); print(cv.shape, (x0,y0,x1,y1))
