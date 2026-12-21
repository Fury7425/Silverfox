"""Generate only synthetic test inputs in a supplied scratch directory."""
import hashlib
from pathlib import Path
import struct
import sys
from PIL import Image, ImageDraw

dest = Path(sys.argv[1])
dest.mkdir(exist_ok=True, parents=True)
width, height = 1312, 800
# A dark left half and bright right half become top and bottom after rotation.
# Every site is a single Bayer measurement. No thumbnail or embedded JPEG.
raster = bytearray()
for y in range(height):
    for x in range(width):
        value = 1200 if x < width // 2 else 36000
        raster.extend(struct.pack('<H', value + 150 * ((x & 1) + (y & 1))))

def dng(**changes):
    fields = {
        254: (4, 0), 256: (4, width), 257: (4, height), 258: (3, 16), 259: (3, 1),
        262: (3, 32803), 271: (2, b'Silverfox\0'), 272: (2, b'Test sensor\0'),
        273: (4, 1024), 274: (3, 6), 277: (3, 1), 278: (4, height), 279: (4, len(raster)),
        33421: (3, 2, 2), 33422: (1, 0, 1, 1, 2), 50706: (1, 1, 4, 0, 0),
        50708: (2, b'Silverfox Test\0'), 50714: (3, 256), 50717: (4, 65535),
        50829: (4, 8, 6, 792, 1306), 50719: (4, 10, 8), 50720: (4, 1280, 768),
        50721: (10, 1,1, 0,1, 0,1, 0,1, 1,1, 0,1, 0,1, 0,1, 1,1), 50778: (3, 21)
    }
    fields.update({int(tag): v for tag, v in changes.items()})
    head = bytearray(struct.pack('<2sHIH', b'II', 42, 8, len(fields)))
    extra = bytearray()
    for tag, (kind, *values) in sorted(fields.items()):
        data = values[0] if kind == 2 else struct.pack('<' + {1:'B',3:'H',4:'I',10:'i'}[kind]*len(values), *values)
        count = len(data) // {1:1,2:1,3:2,4:4,10:8}[kind]
        if len(data) > 4:
            offset = 512 + len(extra)
            extra.extend(data)
            extra.extend(b'\0' * (-len(extra) % 4))
            data = struct.pack('<I', offset)
        head.extend(struct.pack('<HHI4s', tag, kind, count, data))
    head.extend(b'\0'*4)
    return head.ljust(512, b'\0') + extra.ljust(512, b'\0') + raster

(dest/'rotated.dng').write_bytes(dng())
for name, changes in [('cycle', {'330':(4,8)}), ('huge', {'256':(4,0xffffffff)}),
                      ('outside', {'273':(4,0xfffffff0)}), ('short', {'279':(4,16)}),
                      ('crop', {'50720':(4,1300,790)}), ('jpeg', {'259':(3,7)}),
                      ('black', {'50714':(3,65535)}), ('planes', {'50710':(1,1,2,0)}),
                      ('phase', {'50829':(4,9,6,792,1306)})]:
    (dest/(name+'.dng')).write_bytes(dng(**changes))
Image.new('RGB', (64, 48), 'red').save(dest/'plain.tiff')
(dest/'mislabeled.arw').write_bytes((dest/'plain.tiff').read_bytes())
night = Image.new('RGB', (1024, 576), (4,5,7))
ImageDraw.Draw(night).ellipse((503,279,521,297), fill=(255,250,234))
night.save(dest/'night.png')
for path in sorted(dest.iterdir()):
    if path.suffix in ('.dng', '.tiff', '.arw', '.png'):
        print(hashlib.sha256(path.read_bytes()).hexdigest(), path.name)
