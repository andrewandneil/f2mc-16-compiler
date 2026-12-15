#!/usr/bin/env python3
"""Float probe harness.  fp.py [-l LEVELS] [-v] [names...]
Probes: p/NAME.c (optional p/NAME.levels = space-separated level list).
Original output cached in gold/LEVEL/NAME.<hash>.asm.  Compares whole files (._FILE masked)."""
import os, sys, re, glob, hashlib, subprocess, difflib
from concurrent.futures import ThreadPoolExecutor
D = os.path.dirname(os.path.abspath(__file__))
R = os.path.expanduser('~/Claude/worktrees/mrc-wt-float')
BIN = os.environ.get('BIN', R + '/target/release/fcc907')
SOFT = os.path.expanduser('~/opt/softune907-float')
INC = SOFT + '/v30l10/lib/907/INCLUDE'
LV = {'O0': '-O 0', 'O1': '-O 1', 'O3': '-O 3', 'O4': '-O 4', 'KSIZE': '-K SIZE', 'KSPEED': '-K SPEED',
      'KFCONST': '-K FCONST', 'O4F': '-O 4 -K FCONST', 'SMALL': '-O 0 -model SMALL', 'LARGE': '-O 0 -model LARGE',
      'O1L': '-O 1 -model LARGE'}
BASE = '-cpu MB90F549G -g'.split()
def flags(v):
    f = LV[v].split()
    return BASE + ([] if '-model' in f else ['-model', 'MEDIUM']) + f
def win(x): return 'Z:' + x.replace('/', '\\')
def norm(t):
    t = t.replace('\r', '')
    return re.sub(r'\._FILE\t"[^"]*"', '._FILE\t"X"', t)
def gold(name, v):
    src = f'{D}/p/{name}.c'
    h = hashlib.md5((open(src).read() + v).encode()).hexdigest()[:10]
    od = f'{D}/gold/{v}'; os.makedirs(od, exist_ok=True)
    o = f'{od}/{name}.{h}.asm'
    if not os.path.exists(o) and not os.path.exists(o + '.err'):
        with open(o + '.log', 'w') as lf:
            subprocess.run([R + '/tools/softune.sh', 'fcc907s.exe', *flags(v), '-S', f'{name}.c', '-o', win(o)],
                           cwd=f'{D}/p', stdout=lf, stderr=lf, stdin=subprocess.DEVNULL, env=dict(os.environ, SOFTUNE=SOFT))
        if not os.path.exists(o):
            os.rename(o + '.log', o + '.err')
        else:
            os.remove(o + '.log')
    return o if os.path.exists(o) else None
def ours(name, v):
    od = f'{D}/ours/{v}'; os.makedirs(od, exist_ok=True)
    o = f'{od}/{name}.asm'
    if os.path.exists(o): os.remove(o)
    r = subprocess.run([BIN, *flags(v), '-S', f'{name}.c', '-o', o, '-sys-include-display', win(INC)],
                       cwd=f'{D}/p', capture_output=True, text=True, errors='replace', env=dict(os.environ, INC907=INC))
    return (o if os.path.exists(o) and r.returncode == 0 else None), (r.stderr + r.stdout).strip()
args = sys.argv[1:]
levels = ['O0', 'O1', 'O3', 'O4', 'KSIZE', 'KSPEED']
verbose = False
if args and args[0] == '-l':
    levels = args[1].split(','); args = args[2:]
if args and args[0] == '-v':
    verbose = True; args = args[1:]
names = args or sorted(os.path.basename(x)[:-2] for x in glob.glob(f'{D}/p/*.c'))
jobs = []
for n in names:
    lf = f'{D}/p/{n}.levels'
    lv = open(lf).read().split() if os.path.exists(lf) else levels
    for v in lv:
        if v in levels or args: jobs.append((n, v))
with ThreadPoolExecutor(4) as ex:
    golds = dict(zip(jobs, ex.map(lambda j: gold(*j), jobs)))
res = {}
with ThreadPoolExecutor(8) as ex:
    oursr = dict(zip(jobs, ex.map(lambda j: ours(*j), jobs)))
per = {}
for j in jobs:
    g = golds[j]; o, err = oursr[j]
    if g is None: st = 'GERR'
    elif o is None: st = 'FAIL'
    else:
        a = norm(open(g, encoding='latin1').read()); b = norm(open(o, encoding='latin1').read())
        st = 'ok' if a == b else 'diff'
        if st == 'diff' and verbose:
            print(f'--- {j[0]} {j[1]}')
            for l in list(difflib.unified_diff(a.split('\n'), b.split('\n'), 'gold', 'ours', n=2, lineterm=''))[:60]: print(l)
    if st == 'FAIL' and verbose: print(f'--- {j[0]} {j[1]} FAIL: {err.splitlines()[-1] if err else ""}')
    per.setdefault(j[1], []).append((j[0], st))
for v in per:
    L = per[v]; ok = sum(1 for _, s in L if s == 'ok'); ge = sum(1 for _, s in L if s == 'GERR')
    bad = [f'{n}:{s}' for n, s in L if s not in ('ok', 'GERR')]
    print(f'{v}: {ok}/{len(L) - ge} match' + (f' ({ge} gold errors)' if ge else '') + (('  ' + ' '.join(bad)) if bad and len(bad) < 40 else (f'  {len(bad)} bad' if bad else '')))
