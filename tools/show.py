#!/usr/bin/env python3
"""tools/show.py VAR FILE FUNC: the function's source, then the original's
code under golden/var/VAR (debug directives removed), then ours (-d)."""
import re, sys, os, subprocess
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
var, f, fn = sys.argv[1:4]
src = open(f'{root}/golden/work/{f}.c', encoding='latin1').read().split('\n')
def func(asm):
    t = asm.split(';-------begin_of_function')
    for c in t[1:]:
        if re.search(rf'^_{fn}:', c, re.M):
            return c
    return ''
g = func(open(f'{root}/golden/var/{var}/{f}.asm', encoding='latin1').read())
lines = [int(x) for x in re.findall(r'\._LINE\t0, (\d+)', g)]
pre = re.findall(r'\._LINE\t0, (\d+)\n;-------begin', open(f'{root}/golden/var/{var}/{f}.asm', encoding='latin1').read())
if lines:
    lo, hi = min(lines), max(lines)
    while lo > 1 and not re.match(r'^\w.*\(', src[lo - 2]): lo -= 1
    for i in range(lo - 1, hi):
        print(f'{i+1:5} {src[i]}')
def strip(c):
    return '\n'.join(l for l in c.split('\n') if not re.match(r'\s*\._(?!SYMBOL)', l) and l.strip())
print('----- original')
print(strip(g))
if '-d' in sys.argv:
    print('----- ours')
    print(strip(func(open(f'{root}/target/cmp/{var}/{f}.asm', encoding='latin1').read())))
