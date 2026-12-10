#!/usr/bin/env python3
"""Rank the first differing hunk of every differing function across the
corpus (after tools/compare.py has produced target/cmp/*.asm)."""
import os, re, sys, difflib, collections
sys.path.insert(0, os.path.dirname(__file__))
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
VAR = os.environ.get("VAR")
GOLD = os.path.join(ROOT, "golden", "var", VAR) if VAR else os.path.join(ROOT, "golden", "work")
OUT = os.path.join(ROOT, "target", "cmp", VAR) if VAR else os.path.join(ROOT, "target", "cmp")
def norm(t):
    t = t.replace("\r\n", "\n"); lab = {}; out = []
    def sub(m):
        k = m.group(0); lab.setdefault(k, "L_%d" % len(lab)); return lab[k]
    for l in t.split("\n"):
        if l == ";-------begin_of_function": lab.clear()
        out.append(re.sub(r"\bL_\d+\b", sub, l))
    return out
def chunks(lines):
    out, cur, name = [], [], "<head>"
    for l in lines:
        if l == ";-------begin_of_function":
            out.append((name, cur)); cur, name = [], "?"
        if name == "?" and re.match(r"^_\w+:$", l): name = l[:-1]
        cur.append(l)
    out.append((name, cur)); return out
cnt = collections.Counter(); ex = {}
for f in sorted(os.listdir(GOLD)):
    if not f.endswith(".asm") or not os.path.exists(os.path.join(OUT, f)): continue
    g = dict(chunks(norm(open(os.path.join(GOLD, f), encoding="latin1").read())))
    m = dict(chunks(norm(open(os.path.join(OUT, f), encoding="latin1").read())))
    for n, b in g.items():
        mb = m.get(n, [])
        if mb == b: continue
        d = [x for x in difflib.unified_diff(b, mb, lineterm="", n=0) if not x.startswith(("---", "+++", "@@"))]
        # register saves and frame sizes follow from the body: skip them
        d = [x for x in d if not re.match(r"^[-+]\t(PUSHW|POPW|LINK|\._FUNCTION)\b", x)] or d
        key = "\n".join(re.sub(r"_\w+", "_S", re.sub(r"#-?\d+", "#N", x)) for x in d[:int(os.environ.get("HL","4"))])
        cnt[key] += 1; ex.setdefault(key, (f, n))
for k, c in cnt.most_common(int(sys.argv[1]) if len(sys.argv) > 1 else 15):
    print("=== %d  e.g. %s %s\n%s" % (c, ex[k][0], ex[k][1], k))
