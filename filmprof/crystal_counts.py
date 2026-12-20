"""How many crystals each layer needs when they are developed one by one (develop.py), relative to the formula's count.

  python crystal_counts.py [FILM ...]      writes sources/digitised/crystal_counts.json and the profiles' grain.count. A minute or more per film
"""
import json, sys
import numpy as np
from common import ROOT, save
from develop import Emulsion
from reference import Material

FILE = ROOT/"sources/digitised/crystal_counts.json"
def put():
    """Into the profiles, after they were rebuilt."""
    for pid, c in json.loads(FILE.read_text("utf-8")).items():
        f = ROOT/f"profiles/film/{pid}.json"; p = json.loads(f.read_text("utf-8"))
        if p["grain"].get("count") != c: p["grain"]["count"] = c; save("film", p)
if __name__ == "__main__":
    done = json.loads(FILE.read_text("utf-8")) if FILE.exists() else {}
    for pid in sys.argv[1:] or sorted(f.stem for f in (ROOT/"profiles/film").glob("*.json")):
        F = Material(pid, 0, "film"); E = Emulsion(F, 2.0 if F.n == 3 else 1.0, np.ones(F.n))          # dye clouds allow 2 um cells, four times faster; silver grains are too small for that
        for turn in range(2): E.more *= np.clip([np.exp(2*np.mean([np.log(a/b) for a, b in E.grain(i, seed=turn)])) for i in range(F.n)], .25, 4); E.build()
        done = json.loads(FILE.read_text("utf-8")) if FILE.exists() else {}; done[pid] = np.round(E.more, 2).tolist(); print(pid, done[pid], flush=True); FILE.write_text(json.dumps(done, indent=1), encoding="utf-8")
    put()
