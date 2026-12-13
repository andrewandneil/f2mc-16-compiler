#!/usr/bin/env python3
"""Oracle 2: each source file, linked alone at a fixed address with both
toolchains, must give the same S-records.

  oracle2.py OUTDIR FILE.asm...      [-j N]

Externals of a file are defined by a generated stub module (stubs.asm)
whose values fit the fields that use them: small values for 8-bit and
4-bit fields, the code bank for JMP/CALL targets, and addresses in
another bank for the rest. The first section is placed at 0xFE0000 and
the others follow it. Each file gets OUTDIR/NAME/{softune,ours}.

Prints one line per file and a total.
"""
import os, re, shutil, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import linkprobe  # noqa: E402

FASM = os.path.join(linkprobe.BIN, 'fasm907')
SMALL = ('u8', 's8', 'u4', 'bit1')


def stub_for(asm, work):
    """Assembles with ours to find the externals and how they are used."""
    os.makedirs(work, exist_ok=True)
    obj = os.path.join(work, 'probe.obj')
    subprocess.run([FASM, '-o', obj, asm], capture_output=True)
    if not os.path.exists(obj):
        return None, None
    ext, kinds, first = [], {}, None
    for l in open(obj, encoding='latin-1'):
        f = l.split()
        if not f:
            continue
        if f[0] == 'EXTERN':
            ext.append(f[1])
        elif f[0] == 'SECTION' and first is None and not f[4].startswith('LOCATE'):
            first = f[2]
        elif f[0] == 'FIX':
            for t in f[5:]:
                if t.startswith('X'):
                    kinds.setdefault(t[1:], set()).add(f[3])
    lines = ['\t.PROGRAM stubs']
    for i, n in enumerate(ext):
        k = kinds.get(n, set())
        if k & {'u4'}:
            v = 5
        elif k & set(SMALL):
            v = 0x10 + (i % 0x60)
        elif 'j16' in k:
            v = 0xFE8000 + 2 * i
        else:
            v = 0xF80100 + 4 * i
        lines += [f'\t.GLOBAL {n}', f'{n}\t.EQU 0x{v:X}']
    lines.append('\t.END')
    stub = os.path.join(work, 'stubs.asm')
    open(stub, 'w').write('\n'.join(lines) + '\n')
    return stub, first


def one(args):
    asm, outdir = args
    name = os.path.splitext(os.path.basename(asm))[0]
    d = os.path.join(outdir, name)
    stub, first = stub_for(asm, d)
    if stub is None:
        # ours refused it: so must FASM907S
        t = os.path.join(d, 'fasmcheck')
        os.makedirs(t, exist_ok=True)
        shutil.copy(asm, t)
        linkprobe.run([linkprobe.SOFTUNE_SH, 'FASM907S.EXE', '-cpu', 'MB90F549G', os.path.basename(asm)], t)
        if os.path.exists(os.path.join(t, name + '.obj')):
            return name, 'DIFFERENT (only FASM907S assembles it)'
        return name, 'both failed'
    lopts = ['-sc', f'{first}=0xFE0000'] if first else []
    ok = linkprobe.compare(d, lopts, [asm, stub], quiet=True)
    if ok and not os.path.exists(os.path.join(d, 'softune', 'out.mhx')):
        return name, 'both failed'
    if ok:
        return name, 'same'
    return name, 'DIFFERENT'


def main():
    a = sys.argv[1:]
    j = 4
    if '-j' in a:
        k = a.index('-j')
        j = int(a[k + 1])
        del a[k:k + 2]
    if len(a) < 2:
        print(__doc__)
        return 2
    outdir, files = a[0], [os.path.abspath(x) for x in a[1:]]
    os.makedirs(outdir, exist_ok=True)
    same = failed = 0
    with ThreadPoolExecutor(j) as ex:
        for name, r in ex.map(one, [(f, outdir) for f in files]):
            print(f'{name}: {r}', flush=True)
            same += r == 'same'
            failed += r == 'both failed'
    n = len(files) - failed
    print(f'{same}/{n} files give the same S-records ({100.0 * same / max(1, n):.2f}%)'
          + (f'; {failed} fail to build with both' if failed else ''))
    return 0 if same == n else 1


if __name__ == '__main__':
    sys.exit(main())
