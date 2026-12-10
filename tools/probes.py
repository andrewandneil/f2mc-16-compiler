#!/usr/bin/env python3
"""Checks our output on golden/probes/*.c against the original's
(golden/probes/NAME_MODEL.asm, compiled with -cpu MB90F549G -model MODEL -g -S,
or the flags in NAME.flags). Prints the files that differ."""
import glob, os, subprocess, sys, tempfile
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
pd = os.path.join(root, 'golden', 'probes')
inc = os.path.expanduser('~/opt/softune907/v30l10/lib/907/include')
bad = 0
total = 0
for ref in sorted(glob.glob(os.path.join(pd, '*_*.asm'))):
    base = os.path.basename(ref)[:-4]
    name, model = base.rsplit('_', 1)
    src = os.path.join(pd, name + '.c')
    flags = ['-g', '-S']
    ff = os.path.join(pd, name + '.flags')
    if os.path.exists(ff):
        flags = open(ff).read().split()
    with tempfile.TemporaryDirectory() as td:
        out = os.path.join(td, 'o.asm')
        subprocess.run([os.path.join(root, 'target/release/fcc907'), '-cpu', 'MB90F549G', '-model', model] + flags + [src, '-o', out],
                       env=dict(os.environ, INC907=inc), cwd=td, capture_output=True)
        strip = lambda t: [l for l in t.splitlines() if '._FILE' not in l]
        a = strip(open(ref, errors='replace').read())
        b = strip(open(out, errors='replace').read()) if os.path.exists(out) else []
    total += 1
    if a != b:
        bad += 1
        print(f'{base}: differs')
print(f'probes identical {total - bad}/{total}')
sys.exit(1 if bad else 0)
