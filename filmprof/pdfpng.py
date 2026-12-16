"""Draw a PDF page's vector paths (numbered) to PNG: python pdfpng.py FILE PAGE OUT.png [x0 y0 x1 y1]"""
import sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).parent))
import pdfvec
from PIL import Image, ImageDraw
f, pg, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
box = [float(v) for v in sys.argv[4:8]] or [0, 0, 595, 842]
paths, texts = pdfvec.load(f, pg)
k = 1500 / max(box[2]-box[0], box[3]-box[1]); H = (box[3]-box[1])*k
im = Image.new("RGB", (int((box[2]-box[0])*k), int(H)), "white"); d = ImageDraw.Draw(im)
T = lambda p: ((p[0]-box[0])*k, H-(p[1]-box[1])*k)
col = ["#c00", "#06c", "#080", "#a0a", "#c60", "#088"]
for i, p in enumerate(paths):
    n = max(map(len, p["pts"])); c = col[i % 6] if n > 12 and not p["fill"] else "#999"
    for s in p["pts"]:
        if len(s) > 1 and not (p["fill"] and n < 6): d.line([T(q) for q in s], fill=c, width=3 if c != "#999" else 1)
    if c != "#999": d.text(T(p["pts"][0][len(p["pts"][0])//2]), str(i), fill=c, font_size=22)
for x, y, s in texts:
    d.text((T((x, y))[0], T((x, y))[1]-16), s.encode("latin-1", "replace").decode("latin-1"), fill="black", font_size=15)
im.save(out)
