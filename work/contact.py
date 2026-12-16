import sys; sys.path.insert(0, "filmprof")
from reference import *
from PIL import Image, ImageDraw
src, out, w, items = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4:]
P = load_photo(src, w); tiles = []
from PIL import ImageOps
o = ImageOps.exif_transpose(Image.open(src)).convert("RGB").resize((P.shape[1], P.shape[0])); tiles.append(("original JPEG", o))
for it in items:
    f, *r = it.split(","); kw = {}
    for q in r: k, v = q.split("="); kw[k] = v if k in ("paper",) or not v.replace(".", "").replace("-", "").isdigit() else float(v)
    for k in ("dev", "grade"):
        if isinstance(kw.get(k), float): kw[k] = int(kw[k])
    tiles.append((it, Image.fromarray(render(P, f, **kw))))
n = min(4, len(tiles)) if P.shape[1] > P.shape[0] else min(5, len(tiles)); rows = -(-len(tiles)//n); W, H = P.shape[1], P.shape[0]
im = Image.new("RGB", (n*W, rows*(H+26)), "#222"); d = ImageDraw.Draw(im)
for i, (t, p) in enumerate(tiles): im.paste(p, (i%n*W, i//n*(H+26)+26)); d.text((i%n*W+6, i//n*(H+26)+2), t, fill="white", font_size=18)
im.save(out, quality=90)
