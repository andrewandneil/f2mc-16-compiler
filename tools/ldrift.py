#!/usr/bin/env python3
"""Per file: label-number offset (orig - ours) at each function; prints where it changes."""
import os, re, sys
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GOLD = os.path.join(ROOT, "golden", "work"); OUT = os.path.join(ROOT, "target", "cmp")
def chunks(t):
    out, cur, name = [], [], "<head>"
    for l in t.replace("\r\n", "\n").split("\n"):
        if l == ";-------begin_of_function":
            out.append((name, cur)); cur, name = [], "?"
        if name == "?" and re.match(r"^_\w+:$", l): name = l[:-1]
        cur.append(l)
    out.append((name, cur)); return out
def labs(c):
    return [int(x) for l in c for x in re.findall(r"\bL_(\d+)\b", l) if int(x) < 50000]
files = sys.argv[1:] or sorted(f[:-4] for f in os.listdir(GOLD) if f.endswith(".asm"))
for f in files:
    g = chunks(open(os.path.join(GOLD, f + ".asm"), encoding="latin1").read())
    m = dict(chunks(open(os.path.join(OUT, f + ".asm"), encoding="latin1").read()))
    prev = 0
    for name, b in g:
        a, c = labs(b), labs(m.get(name, []))
        if not a or not c: continue
        d = min(a) - min(c)
        d2 = max(a) - max(c)
        if d != prev:
            print(f, name, "offset at start", d, "(prev", prev, ")")
        prev = d2
