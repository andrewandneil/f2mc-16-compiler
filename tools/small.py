#!/usr/bin/env python3
"""tools/small.py VAR [N] [SKIP]: the smallest differing functions (after a compare run), with diffs."""
import re, glob, os, sys, difflib
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
var = sys.argv[1]; n = int(sys.argv[2]) if len(sys.argv) > 2 else 20; skip = int(sys.argv[3]) if len(sys.argv) > 3 else 0
def funcs(p):
    t = open(p, encoding='latin1').read().split(';-------begin_of_function')
    d = {}
    for c in t[1:]:
        m = re.search(r'^(_\w+):', c, re.M)
        # up to the function's end (the next function's debug lines dropped)
        c = c.split('\t._CONFIG\tE\n\t._SYMBOL')[0]
        d[m.group(1)] = c
    return d
res = []
for f in glob.glob(f'{root}/golden/var/{var}/*.asm'):
    b = os.path.basename(f)
    o = f'{root}/target/cmp/{var}/{b}'
    if not os.path.exists(o): continue
    a = funcs(f); bb = funcs(o)
    for k in a:
        if a[k] != bb.get(k):
            cnt = len([l for l in a[k].split('\n') if l.startswith('\t') and not l.startswith('\t.')])
            res.append((cnt, b, k, a[k], bb.get(k, '')))
res.sort()
print(len(res), 'differ')
keep = lambda c: [l for l in c.split('\n') if not re.match(r'\s*\._(TYPED|CONFIG|FUNCTION|POINTER|ARRAY|FPARAM)', l)]
for cnt, b, k, x, y in res[skip:skip + n]:
    print(f'##### {b} {k} ({cnt})')
    for l in difflib.unified_diff(keep(x), keep(y), 'orig', 'ours', n=2, lineterm=''):
        if not l.startswith(('---', '+++')): print(l)
