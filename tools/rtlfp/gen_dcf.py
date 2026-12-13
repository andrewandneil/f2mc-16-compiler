#!/usr/bin/env python3
"""FCMPL/FTESTL condition-code drivers: every pair of 28 values, entered
with CCR 00H and 1FH; after each call A's low byte, AH's low byte and CCR
go to the output port. Written as PARTS files OUTk.asm (one bank each).
gen_dcf.py OUT PARTS"""
import json, sys
out, parts = sys.argv[1], int(sys.argv[2])
V = [0, 1, 0x000FFFFFFFFFFFFF, 0x3FF0000000000000, 0x3FF0000000000001, 0x3FF8000000000000, 0x7FEFFFFFFFFFFFFF, 0x0010000000000000,
     0x7FF0000000000000, 0x7FF0000000000001, 0x7FF8000000000000, 0x4000000000000000, 0x3FFFFFFFFFFFFFFF, 0x3FF0000100000000]
V = V + [v | 1 << 63 for v in V]
cases = [('c', a, b, c) for a in V for b in V for c in (0, 0x1F)] + [('t', a, 0, c) for a in V for c in (0, 0x1F)]
head = ['\t.PROGRAM\tdrv', '\t.SECTION\tCODE_drv, CODE, ALIGN=1', '\t.IMPORT\tFCMPL, FTESTL', '\t.GLOBAL\t_main', '_main:']
def one(c):
    kind, a, b, ccr = c
    L = []
    for x in ((a, b) if kind == 'c' else (a,)):
        for w in (x >> 32, x & 0xFFFFFFFF):
            L += ['\tMOVL\tA, #%d' % w, '\tPUSHW\tAH', '\tPUSHW\tA']
    L += ['\tMOVL\tA, #305419896', '\tAND\tCCR, #0E0H', '\tOR\tCCR, #%d' % ccr, '\tCALLP\t' + ('FCMPL' if kind == 'c' else 'FTESTL'),
          '\tPUSHW\tPS', '\tMOV\t0FFF0H, A', '\tSWAPW', '\tMOV\t0FFF0H, A', '\tPOPW\tA', '\tMOV\t0FFF0H, A']
    return L
step = -(-len(cases) // parts)
for p in range(parts):
    cs = cases[p * step:(p + 1) * step]
    open(f'{out}{p}.asm', 'w').write('\n'.join(head + sum((one(c) for c in cs), []) + ['\tMOV\t0FFF2H, A', '\t.END']) + '\n')
    json.dump(cs, open(f'{out}{p}.asm.json', 'w'))
