#!/usr/bin/env python3
"""Differential test of the float helpers: one driver (compiled once, by our
fcc907), linked once with Softune's LIB905M.LIB (FASM907S/FLNK907S/F2MS,
black box) and once with ours (fasm907/flnk907/f2ms, asm/lib/rtlfp.asm and
rtl907.asm); both run from reset in f2run and their outputs compared.

  fprt.py [-v] [-orig] [-O "opts"] TEST.c|TEST.asm [WATCH...]

TEST.c is compiled by our fcc907 and includes t.h (next to this file); a
TEST.asm driver is used as it is. Results go to $FPRT_WORK (./work).
WATCH: helper names whose entries the emulator reports (registers changed,
stack depth). RTLFPC names another rtlfpc.asm to link in place of ours.
"""
import os, re, subprocess, sys, shutil
H = os.path.dirname(os.path.abspath(__file__))
W = os.path.dirname(os.path.dirname(H))          # the repository
REL = W + '/target/release'
AREL = W + '/target/release'
SOFT = os.environ.get('SOFTUNE') or sys.exit('set SOFTUNE to the Softune folder (a private Wine prefix is best)')
F2RUN = os.environ.get('F2RUN') or sys.exit('set F2RUN to an F2MC-16LX emulator (output port FFF0H, halt FFF2H)')
WORK = os.environ.get('FPRT_WORK', os.path.join(os.getcwd(), 'work'))
ENV = dict(os.environ, SOFTUNE=SOFT)
SC = ['-sc', 'CODE_start907=0xFF8000,CODE*,LIBCODE', '-sc', 'DIRINIT=0x200,DIRDATA,DIR,INIT=0x400,DATA,STACK=0x7000',
      '-sc', 'DCONST=0x8000,DIRCONST']


def sh(cmd, cwd):
    r = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, encoding='latin-1', env=ENV)
    return r.returncode, (r.stdout + r.stderr).replace('\r', '')


def soft(tool, *a, cwd):
    return sh([W + '/tools/softune.sh', tool, *a], cwd)


def symbols(mapfile):
    syms = {}
    for l in open(mapfile, encoding='latin-1'):
        m = re.match(r'\s*([0-9A-F]{8})\(ABS\)\s+(?:Addr\.\s+\S+\s+)?@?\s*(\S+)\s*$', l.replace('\r', ''))
        if m:
            syms[m.group(2)] = int(m.group(1), 16)
    return syms


def build(test, d, copts, which):
    os.makedirs(d, exist_ok=True)
    if test.endswith('.asm'):
        shutil.copy(test, d + '/drv.asm')
    else:
        shutil.copy(test, d + '/drv.c')
        for h in os.listdir(H):
            if h.endswith('.h'):
                shutil.copy(H + '/' + h, d)
        rc, m = sh([REL + '/fcc907', '-cpu', 'MB90F549G', '-model', 'MEDIUM', *copts, '-S', 'drv.c', '-o', 'drv.asm'], d)
        if rc:
            sys.exit('compile: ' + m)
    shutil.copy(W + '/asm/lib/start907.asm', d)
    res = {}
    if 'ours' in which:
        o = os.path.join(d, 'ours')
        os.makedirs(o, exist_ok=True)
        srcs = [(d + '/drv.asm', 'drv'), (d + '/start907.asm', 'start907'), (W + '/asm/lib/rtl907.asm', 'rtl907'), (W + '/asm/lib/rtlfp.asm', 'rtlfp'), (os.environ.get('RTLFPC', W + '/asm/lib/rtlfpc.asm'), 'rtlfpc')]
        for p, f in srcs:
            rc, m = sh([AREL + '/fasm907', '-o', f'{o}/{f}.obj', p], d)
            if rc: sys.exit(f'fasm907 {f}: ' + m)
        rc, m = sh([AREL + '/flnk907', '-o', 'p.abs', '-m', 'p.map', *SC, 'start907.obj', 'drv.obj', 'rtlfp.obj', 'rtlfpc.obj', 'rtl907.obj'], o)
        if rc: print('flnk907: ' + m.strip())
        if os.path.exists(o + '/p.mhx'): os.remove(o + '/p.mhx')
        sh([AREL + '/f2ms', 'p.abs'], o)
        res['ours'] = (o + '/p.mhx', symbols(o + '/p.map'))
    if 'orig' in which:
        s = os.path.join(d, 'orig')
        os.makedirs(s, exist_ok=True)
        for f in ('drv', 'start907'):
            shutil.copy(f'{d}/{f}.asm', s)
        if not os.path.exists(s + '/drv.obj') or open(s + '/drv.asm').read() != getattr(build, 'last', None):
            soft('FASM907S.EXE', '-cpu', 'MB90F549G', 'drv.asm', cwd=s)
            soft('FASM907S.EXE', '-cpu', 'MB90F549G', 'start907.asm', cwd=s)
        lib = SOFT + '/v30l10/lib/907'
        for p in ('p.abs', 'p.mhx'):
            if os.path.exists(f'{s}/{p}'): os.remove(f'{s}/{p}')
        rc, m = soft('FLNK907S.EXE', '-cpu', 'MB90F549G', '-a', '-o', 'p.abs', '-m', 'p.map', '-L', 'Z:' + lib.replace('/', '\\'), '-l', 'lib905m.lib', *SC, 'start907.obj', 'drv.obj', cwd=s)
        if not os.path.exists(s + '/p.abs'): sys.exit('FLNK907S: ' + m)
        soft('F2MS.EXE', 'p.abs', cwd=s)
        res['orig'] = (s + '/p.mhx', symbols(s + '/p.map'))
    return res


def run(mhx, syms, watch):
    global LASTOUT
    if not os.path.exists(mhx): return 'NO IMAGE'
    args = [F2RUN, mhx]
    for w in watch:
        a = syms.get('_' + w, syms.get(w))
        if a is not None:
            args += ['-watch', f'{w}={a:06X}']
    r = subprocess.run(args, capture_output=True, text=True)
    return r.stdout


def main():
    a = sys.argv[1:]
    verbose = False
    copts = ['-O', '0']
    which = ('orig', 'ours')
    while a and a[0].startswith('-'):
        x = a.pop(0)
        if x == '-v': verbose = True
        elif x == '-O': copts = a.pop(0).split()
        elif x == '-orig': which = ('orig',)
    test = os.path.abspath(a[0])
    watch = a[1:]
    d = os.path.join(WORK, os.path.splitext(os.path.basename(test))[0])
    res = build(test, d, copts, which)
    outs = {k: run(v[0], v[1], watch) for k, v in res.items()}
    if len(outs) == 1:
        print(next(iter(outs.values())))
        return 0
    o, u = outs['orig'], outs['ours']
    open(d + '/orig.out', 'w').write(o)
    open(d + '/ours.out', 'w').write(u)
    def part(t, key): return [l for l in t.splitlines() if l.startswith(key)]
    ok = True
    for key in ('OUT', 'HALT', 'FAULT', 'TIMEOUT', 'LOOP'):
        if part(o, key) != part(u, key):
            ok = False
            print('DIFF', key)
    po, pu = part(o, 'OUT'), part(u, 'OUT')
    if po != pu and po and pu:
        bo, bu = bytes.fromhex(po[0][4:]), bytes.fromhex(pu[0][4:])
        k = next((i for i in range(min(len(bo), len(bu))) if bo[i] != bu[i]), min(len(bo), len(bu)))
        print(f'  first difference at byte {k} of {len(bo)}/{len(bu)}')
        print(f'    orig: {bo[max(0,k-16):k + 24].hex()}')
        print(f'    ours: {bu[max(0,k-16):k + 24].hex()}')
    if verbose or not ok:
        for name, t in (('orig', o), ('ours', u)):
            print(f'  {name}: ' + ' | '.join(l[:200] for l in t.splitlines() if not l.startswith('OUT')))
    print('SAME' if ok else 'DIFFERENT')
    return 0 if ok else 1


if __name__ == '__main__':
    sys.exit(main())
