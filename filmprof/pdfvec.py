"""Minimal vector-PDF reader: lists drawn paths and text positions on a page.

Enough for data-sheet charts (Flate streams, object streams, form XObjects, page CTM).
Usage: python pdfvec.py FILE.pdf PAGE [OUT.png]     page is 1-based
"""
# ponytail: no encryption, no fonts beyond latin-1 text, no clipping. Swap in pdfplumber if a sheet needs more.
import re, sys, zlib
import numpy as np

TOK = re.compile(rb"\s*(?:%[^\r\n]*[\r\n])*\s*(<<|>>|\[|\]|\((?:\\.|[^\\()]|\((?:\\.|[^\\()])*\))*\)|<[0-9A-Fa-f\s]*>|/[^\s<>\[\]()/%]*|[^\s<>\[\]()/%]+)", re.S)

class Ref(tuple): pass
class Name(str): pass

def parse(buf, pos=0):
    """Parse one PDF object at pos, return (value, newpos)."""
    m = TOK.match(buf, pos)
    if not m: raise EOFError
    t, pos = m.group(1), m.end()
    if t == b"<<":
        d = {}
        while True:
            m = TOK.match(buf, pos)
            if m.group(1) == b">>": return d, m.end()
            k = Name(m.group(1)[1:].decode("latin-1")); v, pos = parse(buf, m.end()); d[k] = v
    if t == b"[":
        a = []
        while True:
            m = TOK.match(buf, pos)
            if m.group(1) == b"]": return a, m.end()
            v, pos = parse(buf, pos); a.append(v)
    if t[:1] == b"/": return Name(t[1:].decode("latin-1")), pos
    if t[:1] in b"(<": return t, pos
    if re.fullmatch(rb"\d+", t):
        r = re.compile(rb"\s+(\d+)\s+R(?![A-Za-z])").match(buf, pos)
        if r: return Ref((int(t), int(r.group(1)))), r.end()
    try: return float(t), pos
    except ValueError: return t, pos

class Pdf:
    def __init__(self, data):
        self.objs, self.raw = {}, {}
        for m in re.finditer(rb"(?:^|[\r\n\s])(\d+)\s+(\d+)\s+obj\b", data):
            try: v, p = parse(data, m.end())
            except Exception: continue
            n = int(m.group(1)); self.objs[n] = v
            s = re.compile(rb"\s*stream\r?\n").match(data, p)
            if s and isinstance(v, dict):
                L = v.get("Length")
                end = s.end()+int(L) if isinstance(L, float) else data.find(b"endstream", s.end())
                self.raw[n] = data[s.end():end]
        for n, v in list(self.objs.items()):
            if isinstance(v, dict) and v.get("Type") == "ObjStm":
                b = self.stream(n); first = int(v["First"]); nums = b[:first].split()
                for i in range(int(v["N"])):
                    try: self.objs[int(nums[2*i])] = parse(b, first+int(nums[2*i+1]))[0]
                    except Exception: pass
    def get(self, v):
        while isinstance(v, Ref): v = self.objs.get(v[0])
        return v
    def stream(self, n):
        f = self.get(self.objs[n].get("Filter")); b = self.raw[n]
        f = f if isinstance(f, list) else [f]
        for x in f:
            if x == "FlateDecode":
                d = zlib.decompressobj(); b = d.decompress(b)
        return b
    def pages(self):
        root = next(v for v in self.objs.values() if isinstance(v, dict) and v.get("Type") == "Catalog")
        out = []
        def walk(ref, inh):
            n = self.get(ref); inh = {**inh, **{k: n[k] for k in ("Resources", "MediaBox") if k in n}}
            if n.get("Type") == "Pages":
                for k in self.get(n["Kids"]): walk(k, inh)
            else: out.append({**inh, **n})
        walk(root["Pages"], {}); return out

def bezier(p0, p1, p2, p3, n=12):
    t = np.linspace(0, 1, n+1)[1:, None]
    return (1-t)**3*p0 + 3*(1-t)**2*t*p1 + 3*(1-t)*t*t*p2 + t**3*p3

def draw(pdf, page, images=None):
    """Return (paths, texts). path = dict(pts=[Nx2 arrays], w, dash, color, fill). Coordinates in points."""
    paths, texts = [], []; images = [] if images is None else images
    def run(buf, res, ctm):
        res = pdf.get(res) or {}; xo = pdf.get(res.get("XObject")) or {}
        st = dict(ctm=ctm, w=1.0, dash=(), color=(0,), fillc=(0,)); stack, ops, sub = [], [], []
        cur = np.zeros(2); tm = tl = np.eye(3); lead = 0.0; pos = 0
        P = lambda a: np.array([float(a[0]), float(a[1])])
        X = lambda p: (np.c_[np.atleast_2d(p), np.ones(len(np.atleast_2d(p)))] @ st["ctm"])[:, :2]
        M = lambda a: np.array([[a[0], a[1], 0], [a[2], a[3], 0], [a[4], a[5], 1]], float)
        while True:
            try: v, pos = parse(buf, pos)
            except EOFError: break
            except Exception: pos += 1; continue
            if not isinstance(v, bytes) or v[:1] in (b"(", b"<"): ops.append(v); continue
            o, a = v.decode("latin-1"), ops; ops = []
            try:
                if o == "q": stack.append(dict(st))
                elif o == "Q": st = stack.pop()
                elif o == "cm": st["ctm"] = M(a) @ st["ctm"]
                elif o == "w": st["w"] = float(a[0])
                elif o == "d": st["dash"] = tuple(float(x) for x in a[0])
                elif o in ("G", "RG", "K", "SC", "SCN"): st["color"] = tuple(x for x in a if isinstance(x, float))
                elif o in ("g", "rg", "k", "sc", "scn"): st["fillc"] = tuple(x for x in a if isinstance(x, float))
                elif o == "m": cur = P(a); sub.append([cur])
                elif o == "l": cur = P(a); sub[-1].append(cur)
                elif o in "cvy" and len(o) == 1:
                    q = [P(a[i:i+2]) for i in range(0, len(a), 2)]
                    c = {"c": q, "v": [cur]+q, "y": q+[q[-1]]}[o]
                    sub[-1].extend(bezier(cur, *c)); cur = c[2]
                elif o == "h": sub[-1].append(sub[-1][0])
                elif o == "re":
                    x, y, w, h = map(float, a); sub.append([np.array(p) for p in ((x,y),(x+w,y),(x+w,y+h),(x,y+h),(x,y))])
                elif o in ("S", "s", "B", "B*", "b", "b*", "f", "F", "f*", "n"):
                    if o != "n" and sub:
                        k = float(np.sqrt(abs(np.linalg.det(st["ctm"][:2, :2]))))
                        paths.append(dict(pts=[X(np.array(s)) for s in sub], w=st["w"]*k, dash=tuple(x*k for x in st["dash"]),
                                          color=st["fillc"] if o[0] in "fF" else st["color"], fill=o[0] in "fFBb"))
                    sub = []
                elif o == "BT": tm = tl = np.eye(3)
                elif o == "Tm": tm = tl = M(a)
                elif o in ("Td", "TD"):
                    if o == "TD": lead = -float(a[1])
                    tl = M([1, 0, 0, 1, a[0], a[1]]) @ tl; tm = tl
                elif o == "TL": lead = float(a[0])
                elif o == "T*": tl = M([1, 0, 0, 1, 0, -lead]) @ tl; tm = tl
                elif o in ("Tj", "TJ", "'"):
                    items = a[0] if isinstance(a[0], list) else [a[0]]
                    s = b"".join(x[1:-1] for x in items if isinstance(x, bytes) and x[:1] == b"(").decode("latin-1")
                    p = (tm @ st["ctm"])[2, :2]; texts.append((round(float(p[0]), 1), round(float(p[1]), 1), s))
                elif o == "Do":
                    r = xo.get(a[0]); d = pdf.get(r)
                    if d and d.get("Subtype") == "Image": images.append((r[0], st["ctm"].copy()))
                    if d and d.get("Subtype") == "Form":
                        m = M(pdf.get(d["Matrix"])) if "Matrix" in d else np.eye(3)
                        run(pdf.stream(r[0]), d.get("Resources", res), m @ st["ctm"])
            except (IndexError, ValueError, KeyError, TypeError): pass
    c = page["Contents"]; c = c if isinstance(c, list) and not isinstance(c, Ref) else [c]
    if len(c) == 1 and isinstance(pdf.get(c[0]), list): c = pdf.get(c[0])
    run(b"\n".join(pdf.stream(r[0]) for r in c), page.get("Resources"), np.eye(3))
    return paths, texts

def load(path, page):
    pdf = Pdf(open(path, "rb").read()); return draw(pdf, pdf.pages()[page-1])

if __name__ == "__main__":
    paths, texts = load(sys.argv[1], int(sys.argv[2]))
    for i, p in enumerate(paths):
        a = np.vstack(p["pts"]); lo, hi = a.min(0), a.max(0)
        print(i, "sub", len(p["pts"]), "n", len(a), "x %.1f..%.1f y %.1f..%.1f" % (lo[0], hi[0], lo[1], hi[1]), "w %.2f" % p["w"], "dash", [round(x, 1) for x in p["dash"]], "fill" if p["fill"] else "", p["color"])
    for t in texts: print("T", t)
