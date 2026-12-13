#!/usr/bin/env python3
"""Builds the same sources with Softune (FASM907S, FLNK907S, F2MS) and
with ours (fasm907, flnk907, f2ms), and compares the S-records.

  linkprobe.py DIR [LINK OPTIONS...] -- FILE.asm...

Outputs go to DIR/softune and DIR/ours. Prints 'same' or a diff.
Needs SOFTUNE (see tools/softune.sh) for the Softune side.
"""
import os, shutil, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SOFTUNE_SH = os.path.join(ROOT, 'tools', 'softune.sh')
BIN = os.path.join(ROOT, 'target', 'release')


def run(cmd, cwd):
    r = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, encoding='latin-1')
    return r.returncode, r.stdout + r.stderr


def build(side, d, srcs, lopts, cpu=('-cpu', 'MB90F549G')):
    out = os.path.join(d, side)
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    for s in srcs:
        shutil.copy(s, out)
    msgs = []
    objs = []
    for s in srcs:
        b = os.path.basename(s)
        o = os.path.splitext(b)[0] + '.obj'
        if side == 'softune':
            rc, m = run([SOFTUNE_SH, 'FASM907S.EXE', *cpu, b], out)
        else:
            rc, m = run([os.path.join(BIN, 'fasm907'), '-o', o, b], out)
        msgs.append(m)
        objs.append(o)
    if side == 'softune':
        rc, m = run([SOFTUNE_SH, 'FLNK907S.EXE', *cpu, '-a', *lopts, '-o', 'out.abs', *objs], out)
    else:
        rc, m = run([os.path.join(BIN, 'flnk907'), *lopts, '-o', 'out.abs', *objs], out)
    msgs.append(m)
    if side == 'softune':
        run([SOFTUNE_SH, 'F2MS.EXE', 'out.abs'], out)
    else:
        run([os.path.join(BIN, 'f2ms'), 'out.abs'], out)
    p = os.path.join(out, 'out.mhx')
    mhx = open(p, 'rb').read() if os.path.exists(p) and os.path.exists(os.path.join(out, 'out.abs')) else None
    return mhx, ''.join(msgs)


def compare(d, lopts, srcs, quiet=False):
    a, am = build('softune', d, srcs, lopts)
    b, bm = build('ours', d, srcs, lopts)
    if a == b:
        if not quiet:
            print('same' if a is not None else 'same (both failed)')
        return True
    if not quiet:
        print('DIFFERENT')
        print('--- softune:\n' + am.strip())
        print('--- ours:\n' + bm.strip())
        if a is not None and b is not None:
            al = a.decode().splitlines()
            bl = b.decode().splitlines()
            import difflib
            for l in list(difflib.unified_diff(al, bl, 'softune', 'ours', lineterm='', n=1))[:40]:
                print(l)
    return False


def main():
    a = sys.argv[1:]
    if len(a) < 3 or '--' not in a:
        print(__doc__)
        return 2
    k = a.index('--')
    d, lopts, srcs = a[0], a[1:k], [os.path.abspath(x) for x in a[k + 1:]]
    os.makedirs(d, exist_ok=True)
    return 0 if compare(d, lopts, srcs) else 1


if __name__ == '__main__':
    sys.exit(main())
