#!/usr/bin/env python3
"""Double special-value matrix (zeros, denormals, extremes, infinities,
NaNs, both signs; every pair) in gen_d.py's driver: gen_dspec.py OUT"""
import json, os, subprocess, sys
out = sys.argv[1]
V = [0, 0x0000000000000001, 0x000FFFFFFFFFFFFF, 0x3FF0000000000000, 0x3FF8000000000000, 0x7FEFFFFFFFFFFFFF, 0x0010000000000000,
     0x7FF0000000000000, 0x7FF0000000000001, 0x7FF8000000000000, 0x7FFFFFFFFFFFFFFF, 0x4000000000000000]
V = V + [v | 1 << 63 for v in V]
cases = [(a, b) for a in V for b in V]
def arr(nm, l): return 'static const unsigned long %s[%d] = {%s};\n' % (nm, 2 * len(l), ','.join('0x%08lXUL,0x%08lXUL' % (x & 0xFFFFFFFF, x >> 32) for x in l))
tmp = out + '.tmp'
subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'gen_d.py'), '1', '1', tmp], check=True)
src = open(tmp).read()
body = src[src.index('double a, b, r;'):].replace('k < 1;', 'k < %d;' % len(cases))
open(out, 'w').write('#include "t.h"\n' + arr('CA', [a for a, b in cases]) + arr('CB', [b for a, b in cases]) + body)
json.dump(cases, open(out + '.json', 'w'))
os.remove(tmp)
os.remove(tmp + '.json')
