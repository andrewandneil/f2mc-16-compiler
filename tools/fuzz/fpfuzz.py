#!/usr/bin/env python3
"""Behavioural differential fuzz of float and double code.

  fpfuzz.py [-O "opts"] [-n FUNCS] SEED [SEED...]     (SEED may be A-B)

Each seed's program (genf.py) is compiled by the original fcc907s and by our
fcc907 with the same options, and run in the emulator three times:
  orig  : original compiler, Softune's lib905m.lib
  ours/o: our compiler, Softune's lib905m.lib (compiler differences only)
  ours  : our compiler, our asm/lib (the whole toolchain)
Lines: SEED  asm=same|diff  then SAME or the runs that differ from orig.
Needs SOFTUNE and F2RUN as for tools/rtlfp/fprt.py. Work files in
$FPRT_WORK (./work-fpfuzz).
"""
import os, subprocess, sys
H = os.path.dirname(os.path.abspath(__file__))
W = os.path.dirname(os.path.dirname(H))
os.environ.setdefault('FPRT_WORK', os.path.join(os.getcwd(), 'work-fpfuzz'))
sys.path.insert(0, W + '/tools/rtlfp')
import fprt  # noqa: E402

WORK = os.environ['FPRT_WORK']


def outlines(t):
    # (a tight loop the emulator caught, LOOP, and one it ran to the end of
    # its budget, TIMEOUT, are both a program that never halts: the same
    # (seed 1213 at -O 4: nested loops sharing j))
    ls = [l for l in t.splitlines() if l.split(' ')[0] in ('OUT', 'HALT', 'FAULT', 'TIMEOUT', 'LOOP')]
    return sorted('NOHALT' if l.split(' ')[0] in ('LOOP', 'TIMEOUT') else l for l in ls)


def one(seed, opts, nf):
    d = os.path.join(WORK, 's%d' % seed)
    os.makedirs(d, exist_ok=True)
    subprocess.run([sys.executable, H + '/genf.py', str(seed), d + '/prog.c', str(nf)], check=True)
    fprt.shutil.copy(W + '/tools/rtlfp/t.h', d)
    flags = ['-cpu', 'MB90F549G', '-model', 'MEDIUM', *opts, '-S', 'prog.c']
    for f in ('orig.asm', 'ours.asm'):
        if os.path.exists(f'{d}/{f}'):
            os.remove(f'{d}/{f}')
    fprt.soft('fcc907s.exe', *flags, '-o', 'Z:' + (d + '/orig.asm').replace('/', '\\'), cwd=d)
    rc, m = fprt.sh([fprt.REL + '/fcc907', *flags, '-o', 'ours.asm'], d)
    if not os.path.exists(d + '/orig.asm'):
        return 'GERR'
    if rc or not os.path.exists(d + '/ours.asm'):
        return 'FAIL ' + m.strip().splitlines()[-1] if m.strip() else 'FAIL'
    a, b = (open(f'{d}/{f}', encoding='latin-1').read().replace('\r', '') for f in ('orig.asm', 'ours.asm'))
    same_asm = a == b
    try:
        ro = fprt.build(d + '/orig.asm', d + '/o', opts, ('orig',))
        ru = fprt.build(d + '/ours.asm', d + '/u', opts, ('orig', 'ours'))
    except SystemExit as e:
        return ('asm=same ' if same_asm else 'asm=diff ') + 'BUILD ' + str(e).strip().splitlines()[0][:120]
    out = {'orig': fprt.run(*ro['orig'], []), 'ours/o': fprt.run(*ru['orig'], []), 'ours': fprt.run(*ru['ours'], [])}
    for k, v in out.items():
        open(f'{d}/{k.replace("/", "_")}.out', 'w').write(v)
    ref = outlines(out['orig'])
    bad = [k for k in ('ours/o', 'ours') if outlines(out[k]) != ref]
    # (a program that never halts: the same output up to the timeout is
    # still a match, reported as such)
    timeout = not any(l.startswith('HALT') for l in ref)
    return ('asm=same ' if same_asm else 'asm=diff ') + ('SAME' + (' timeout' if timeout else '') if not bad else 'DIFF ' + ' '.join(bad))


def main():
    a = sys.argv[1:]
    opts, nf = ['-O', '0'], 6
    while a and a[0].startswith('-'):
        x = a.pop(0)
        if x == '-O':
            opts = a.pop(0).split()
        elif x == '-n':
            nf = int(a.pop(0))
    seeds = []
    for s in a:
        if '-' in s:
            lo, hi = s.split('-')
            seeds += range(int(lo), int(hi) + 1)
        else:
            seeds.append(int(s))
    for s in seeds:
        print(s, one(s, opts, nf), flush=True)


if __name__ == '__main__':
    main()
