import sys
from PIL import Image
a = [Image.open(p) for p in sys.argv[2:]]; W = sum(i.width for i in a); H = max(i.height for i in a)
o = Image.new("RGB", (W, H), "white"); x = 0
for i in a: o.paste(i, (x, 0)); x += i.width
o.save(sys.argv[1])
