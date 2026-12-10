#!/usr/bin/env python3
"""For functions identical after label normalization but not exactly,
show the first exact difference (label numbering issues)."""
import os, re, sys, difflib
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GOLD = os.path.join(ROOT, "golden", "work"); OUT = os.path.join(ROOT, "target", "cmp")
def chunks(t):
    out, cur, name = {}, [], "<head>"
    for l in t.replace("\r\n", "\n").split("\n"):
        if l == ";-------begin_of_function":
            out[name] = cur; cur, name = [], "?"
        if name == "?" and re.match(r"^_\w+:$", l): name = l[:-1]
        cur.append(l)
    out[name] = cur; return out
def norm(c):
    lab = {}
    return [re.sub(r"\bL_\d+\b", lambda m: lab.setdefault(m.group(0), "L%d" % len(lab)), l) for l in c]
n = 0
for f in sorted(os.listdir(GOLD)):
    if not f.endswith(".asm") or not os.path.exists(os.path.join(OUT, f)): continue
    g = chunks(open(os.path.join(GOLD, f), encoding="latin1").read())
    m = chunks(open(os.path.join(OUT, f), encoding="latin1").read())
    for k, b in g.items():
        mb = m.get(k, [])
        if mb == b or norm(mb) != norm(b): continue
        n += 1
        if n <= int(sys.argv[1] if len(sys.argv) > 1 else 10):
            labs = [(x, y) for x, y in zip(b, mb) if x != y][:1]
            print(f, k, labs)
print(n, "functions differ only in label numbers")
