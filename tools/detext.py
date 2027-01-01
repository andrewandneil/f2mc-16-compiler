#!/usr/bin/env python3
"""detext.py [N] [LEVELS] : every ext file compiled N times (default 20) at each
level (default O0,O1,O3,O4,KSIZE,KSPEED) with this tree's fcc907 (or $BIN);
any file whose output is not the same every time is listed as NONDET.

The gate's det.sh compiles the corpus four times; a hash-order or heap-reuse
dependence that shows once in a hundred runs, and only in an ext file, gets
past it (pop3_client at -K SIZE, 2026-12-31).  J sets the number of workers
(default 8); EXT the gate's ext folder.  __TIME__ and __DATE__ strings are
masked before the outputs are compared (NDD21.c, NDD22.c).  HOT lists
LEVEL:file:N entries compiled N times besides (default: the pop3_client case,
300 times; HOT= for none).

ALLOC=1: the N compiles of each file cycle through heap patterns, so that an
output resting on which freed address is given out next shows: glibc as it
is, MALLOC_PERTURB_, no tcache, no fastbins, both, 64 KB more environment,
and tools/nofree.c (an LD_PRELOAD allocator that never frees, so no address
is ever reused; built with cc into the temporary folder).
"""
import os, re, sys, subprocess, hashlib, tempfile
from concurrent.futures import ThreadPoolExecutor
EXT = os.environ.get('EXT', os.path.expanduser('~/Claude/mrc-gate/ext'))
src = open(EXT + '/run.py').read()
src = src[:src.index('mode=sys.argv[1]')]
g = {}
exec(src, g)
root = subprocess.run(['git', 'rev-parse', '--show-toplevel'], capture_output=True, text=True, cwd=os.path.dirname(os.path.abspath(__file__))).stdout.strip()
BIN = os.environ.get('BIN', root + '/target/release/fcc907')
N = int(sys.argv[1]) if len(sys.argv) > 1 else 20
LV = (sys.argv[2] if len(sys.argv) > 2 else 'O0,O1,O3,O4,KSIZE,KSPEED').split(',')
fl = {k: (c, inc) for k, c, inc in g['files']()}
TD = tempfile.mkdtemp(prefix='detext')
print('TREE', root, 'BIN', BIN, flush=True)

ENVS = [{}]
if os.environ.get('ALLOC'):
    so = TD + '/nofree.so'
    subprocess.run(['cc', '-O2', '-shared', '-fPIC', '-o', so, os.path.dirname(os.path.abspath(__file__)) + '/nofree.c'], check=True)
    ENVS = [{}, {'MALLOC_PERTURB_': '165'}, {'GLIBC_TUNABLES': 'glibc.malloc.tcache_count=0'}, {'GLIBC_TUNABLES': 'glibc.malloc.mxfast=0'},
            {'GLIBC_TUNABLES': 'glibc.malloc.tcache_count=0:glibc.malloc.mxfast=0'}, {'DETEXTPAD': 'x' * 65536}, {'LD_PRELOAD': so}]

TIMEDATE = re.compile(rb'\d\d:\d\d:\d\d|[A-Z][a-z][a-z] [ \d]\d \d\d\d\d')

def run(job):
    V, key, N = job
    c, inc = fl[key]
    F = open(g['R'] + f'/golden/var/{V}/FLAGS').read().split() + ['-T', 'p,-B']
    o = f'{TD}/{V}_{key}_{N}.asm'
    hs = set()
    for i in range(N):
        args = [BIN, *F]
        for d in inc:
            args += ['-I', d]
        args += ['-S', os.path.basename(c), '-o', o, '-sys-include-display', g['win'](os.path.dirname(g['SYS']) + '/include')]
        subprocess.run(args, cwd=os.path.dirname(c), env=dict(os.environ, INC907=g['SYS'], **ENVS[i % len(ENVS)]), capture_output=True)
        try:
            hs.add(hashlib.sha1(TIMEDATE.sub(b'T', open(o, 'rb').read())).hexdigest())
            os.remove(o)
        except OSError:
            hs.add('FAIL')
    return V, key, len(hs)

jobs = [(V, k, N) for V in LV for k in fl if os.path.exists(f"{EXT}/gold/{V}/{k}.asm")]
for h in os.environ.get('HOT', 'KSIZE:poolborges_opentcp__pop3_pop3_client:300').split():
    V, k, n = h.split(':')
    jobs.insert(0, (V, k, int(n)))
with ThreadPoolExecutor(int(os.environ.get('J', '8'))) as ex:
    rs = list(ex.map(run, jobs))
bad = [r for r in rs if r[2] > 1]
for V, k, n in bad:
    print('NONDET', V, k, n, 'outputs')
if os.path.exists(TD + '/nofree.so'):
    os.remove(TD + '/nofree.so')
os.rmdir(TD)
print(f'detext: {len(rs)} file-levels x {N} (and HOT): {len(rs) - len(bad)} deterministic, {len(bad)} not')
sys.exit(1 if bad else 0)
