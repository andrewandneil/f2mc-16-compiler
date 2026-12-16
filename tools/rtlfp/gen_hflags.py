#!/usr/bin/env python3
"""Condition codes each helper leaves (not FCMP/FCMPL/FTEST, which
fcmpflags and gen_dcf cover): every helper called with CCR 00H and 1FH on
entry, PS written out at once.
  gen_hflags.py OUT.asm [SEED]       the driver
  gen_hflags.py --check SEED...      each seed's driver linked with
                                     lib905m.lib and with ours, the carries
                                     compared (needs SOFTUNE, F2RUN)
Only the carry is matched (FCMP and FCMPL keep it on two zeros); the other
flags differ."""
import os, re, struct, sys
import random
if sys.argv[1] == '--check':
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import subprocess, fprt
    from collections import Counter
    W = os.environ.setdefault('FPRT_WORK', os.path.join(os.getcwd(), 'work-hflags'))
    for seed in sys.argv[2:]:
        drv = f'{W}/hf{seed}.asm'
        os.makedirs(W, exist_ok=True)
        subprocess.run([sys.executable, os.path.abspath(__file__), drv, seed], check=True)
        r = fprt.build(drv, f'{W}/hf{seed}', ['-O', '0'], ('orig', 'ours'))
        o = {k: [l for l in fprt.run(*r[k], []).splitlines() if l.startswith('OUT')][0][4:] for k in ('orig', 'ours')}
        calls = re.findall(r'\tCALLP\t(\w+)', open(drv).read())
        bad = Counter(h for i, h in enumerate(calls) if (int(o['orig'][2 * i:2 * i + 2], 16) ^ int(o['ours'][2 * i:2 * i + 2], 16)) & 1)
        print(f'seed {seed}: {sum(bad.values())} of {len(calls)} carries differ' + (f' {dict(bad)}' if bad else ''))
    sys.exit(0)
random.seed(int(sys.argv[2]) if len(sys.argv) > 2 else 1)
S = [0.0, -0.0, 1.0, -1.0, 0.001, 1e30, 3.0e-39, 828978601.0] + [random.choice([1,-1]) * 10 ** random.uniform(-40, 38) for _ in range(5)]
D = [0.0, -0.0, 1.0, -2.5, 1e-3, 1e300, 828978601.0] + [random.choice([1,-1]) * 10 ** random.uniform(-300, 300) for _ in range(4)]
I = [0, 1, -1, 32767, -32768] + [random.randint(-32768, 32767) for _ in range(4)]
L = [0, 1, -1, 828978601, -2147483648] + [random.randint(-2**31, 2**31 - 1) for _ in range(4)]
def sb(x): return struct.unpack('<I', struct.pack('<f', x))[0]
def db(x): return struct.unpack('<HHHH', struct.pack('<d', x))
o = ['\t.PROGRAM\tdrv', '\t.SECTION\tCODE_drv, CODE, ALIGN=1',
     '\t.IMPORT\tFADD, FMUL, FDIV, FTOD, DTOF, ITOF, LTOF, FTOI, FTOL, FADDL, FMULL, FDIVL, ITOD, LTOD, DTOI, DTOL',
     '\t.GLOBAL\t_main', '_main:']
def ccr(c):
    o.extend(['\tAND\tCCR, #0E0H', '\tOR\tCCR, #%d' % c])
def out():
    o.extend(['\tPUSHW\tPS', '\tPOPW\tA', '\tMOV\t0FFF0H, A'])
def pushd(x):
    w = db(x)
    for k in (3, 2, 1, 0):
        o.extend(['\tMOVW\tA, #%d' % w[k], '\tPUSHW\tA'])
for c in (0, 0x1F):
    for h in ('FADD', 'FMUL', 'FDIV'):
        for a in S:
            for b in (0.0, 1.0, -0.001, 3.5e5, -2.0e-30):
                o.extend(['\tMOVL\tA, #%d' % sb(b), '\tMOVL\tRL2, A', '\tMOVL\tA, #%d' % sb(a)]); ccr(c)
                o.append('\tCALLP\t' + h); out()
    for a in S:
        o.append('\tMOVL\tA, #%d' % sb(a)); ccr(c); o.append('\tCALLP\tFTOD'); out(); o.append('\tADDSP\t#8')
        o.append('\tMOVL\tA, #%d' % sb(a)); ccr(c); o.append('\tCALLP\tFTOI'); out()
        o.append('\tMOVL\tA, #%d' % sb(a)); ccr(c); o.append('\tCALLP\tFTOL'); out()
    for i in I:
        o.append('\tMOVW\tA, #%d' % (i & 0xFFFF)); ccr(c); o.append('\tCALLP\tITOF'); out()
        o.append('\tMOVW\tA, #%d' % (i & 0xFFFF)); ccr(c); o.append('\tCALLP\tITOD'); out(); o.append('\tADDSP\t#8')
    for i in L:
        o.append('\tMOVL\tA, #%d' % (i & 0xFFFFFFFF)); ccr(c); o.append('\tCALLP\tLTOF'); out()
        o.append('\tMOVL\tA, #%d' % (i & 0xFFFFFFFF)); ccr(c); o.append('\tCALLP\tLTOD'); out(); o.append('\tADDSP\t#8')
    for a in D:
        pushd(a); ccr(c); o.append('\tCALLP\tDTOF'); out()
        pushd(a); ccr(c); o.append('\tCALLP\tDTOI'); out()
        pushd(a); ccr(c); o.append('\tCALLP\tDTOL'); out()
        for h in ('FADDL', 'FMULL', 'FDIVL'):
            for b in (0.0, 1.0):
                pushd(b); pushd(a); ccr(c); o.append('\tCALLP\t' + h); out(); o.append('\tADDSP\t#8')
o.extend(['\tMOV\t0FFF2H, A', 'L_end:', '\tBRA\tL_end', '\t.END'])
open(sys.argv[1], 'w').write('\n'.join(o) + '\n')
