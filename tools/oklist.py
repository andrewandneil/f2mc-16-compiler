#!/usr/bin/env python3
"""List functions identical (after label normalisation) to the original,
one per line, for spotting regressions between builds:
    tools/oklist.py > a; (change, rebuild, compare.py); tools/oklist.py | diff a -"""
import os, re
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GOLD = os.path.join(ROOT, "golden", "work"); OUT = os.path.join(ROOT, "target", "cmp")
VAR = os.environ.get("VAR")
if VAR:
    GOLD = os.path.join(ROOT, "golden", "var", VAR); OUT = os.path.join(OUT, VAR)
def norm(t):
    t = t.replace("\r\n", "\n"); lab = {}; out = []
    t = re.sub(r'(\._FILE\t")C:\\[^"]*\.i"', r'\1TEMP.i"', t)
    def sub(m):
        k = m.group(0); lab.setdefault(k, "L_%d" % len(lab)); return lab[k]
    for l in t.split("\n"):
        if l == ";-------begin_of_function": lab.clear()
        out.append(re.sub(r"\bL_\d+\b", sub, l))
    return out
def chunks(lines):
    out, cur, name = {}, [], "<head>"
    for l in lines:
        if l == ";-------begin_of_function":
            out[name] = cur; cur, name = [], "?"
        if name == "?" and re.match(r"^_\w+:$", l): name = l[:-1]
        cur.append(l)
    out[name] = cur; return out
for f in sorted(os.listdir(GOLD)):
    if not f.endswith(".asm") or not os.path.exists(os.path.join(OUT, f)): continue
    g = chunks(norm(open(os.path.join(GOLD, f), encoding="latin1").read()))
    m = chunks(norm(open(os.path.join(OUT, f), encoding="latin1").read()))
    for n, b in g.items():
        if m.get(n) == b: print(f, n)
