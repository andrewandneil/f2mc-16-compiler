#!/usr/bin/env python3
"""tools/ldelta.py VAR: functions after which our label numbering drifts
from the original's (by how much)."""
import re, sys, glob, os, collections
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
var = sys.argv[1]
out = []
for f in sorted(glob.glob(f'{root}/golden/var/{var}/*.asm')):
    o = f'{root}/target/cmp/{var}/' + os.path.basename(f)
    if not os.path.exists(o): continue
    a = open(f, encoding='latin1').read().split(';-------begin_of_function')
    b = open(o, encoding='latin1').read().split(';-------begin_of_function')
    prev = 0; pn = None
    for x, y in zip(a[1:], b[1:]):
        n = re.search(r'^(_\w+):', x, re.M).group(1)
        la = [int(v) for v in re.findall(r'L_(\d+)', x)]; lb = [int(v) for v in re.findall(r'L_(\d+)', y)]
        if la and lb:
            d = min(la) - min(lb)
            if d != prev:
                out.append((os.path.basename(f), pn, n, d - prev))
            prev = d
        pn = n
for r in out: print(*r)
print(len(out), file=sys.stderr)
