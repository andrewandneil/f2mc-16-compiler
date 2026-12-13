#!/usr/bin/env python3
"""Builds the runtime libraries with our own tools.

  mklib.py [-o DIR] [-O "COMPILER OPTIONS"] [-v]

Writes DIR/lib905m.lib (the C library and the compiler's helpers) and
DIR/lib905mif.lib (low-level I/O for the emulator/simulator: see
LIB-NOTES.md), plus DIR/start907.obj. DIR defaults to target/lib in the
repository. Each C source is compiled by fcc907 with our headers
(include/), assembled by fasm907, and added to the library by flib907.
"""
import os, subprocess, sys, shutil

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
BIN = os.path.join(ROOT, 'target', 'release')
INC = os.path.join(ROOT, 'include')
LIBC = os.path.join(HERE, 'libc')
LIBIO = os.path.join(HERE, 'libio')

# string functions: name -> number of pointer arguments whose kind the
# variants of _string.h choose
VARIANTS = {
    'memchr': 1, 'memcmp': 2, 'memcpy': 2, 'memmove': 2, 'memset': 1,
    'strcat': 2, 'strchr': 1, 'strcmp': 2, 'strcpy': 2, 'strcspn': 2,
    'strlen': 1, 'strncat': 2, 'strncmp': 2, 'strncpy': 2, 'strpbrk': 2,
    'strrchr': 1, 'strspn': 2, 'strstr': 2,
}
# plain names that rtl907.asm already supplies
IN_RTL = {'memcpy', 'memset', 'memcmp'}
KIND = {'N': '__near', 'F': '__far'}
# sources compiled with other options, to avoid compiler faults
# (asm/LIB-NOTES.md, "Compiler issues found"): at -O 1 and above fcc907
# writes an unallocated register (VL1) for qsort.c, and at -O 4 it gives
# _doscan.c branches that are out of range
OPTIONS = {'qsort': ['-O', '0'], '_doscan': ['-O', '0']}


def run(cmd, cwd=None, verbose=False):
    if verbose:
        print(' '.join(cmd))
    r = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, encoding='latin-1')
    if r.returncode != 0 or 'E4' in r.stdout + r.stderr:
        sys.stderr.write(' '.join(cmd) + '\n' + r.stdout + r.stderr)
        sys.exit(1)
    return r.stdout + r.stderr


def units():
    """(module name, source to compile, extra #defines)"""
    out = []
    for f in sorted(os.listdir(LIBC)):
        base, ext = os.path.splitext(f)
        if ext == '.asm':
            out.append((base, os.path.join(LIBC, f), None))
        elif ext == '.c':
            src = os.path.join(LIBC, f)
            n = VARIANTS.get(base)
            if n is None:
                out.append((base, src, None))
                continue
            if base not in IN_RTL:
                out.append((base, src, None))
            if n == 1:
                for k in 'NF':
                    out.append((f'_{base}{k}', src, {'NAME': f'_{base}{k}', 'P1': KIND[k]}))
            else:
                # the suffix names the second argument's kind first: _strcpyFN
                # copies from a __far string to a __near one
                for suf, (p1, p2) in (('NN', 'NN'), ('FF', 'FF'), ('FN', 'NF'), ('NF', 'FN')):
                    out.append((f'_{base}{suf}', src, {'NAME': f'_{base}{suf}', 'P1': KIND[p1], 'P2': KIND[p2]}))
    return out


def main():
    a = sys.argv[1:]
    out = os.path.join(ROOT, 'target', 'lib')
    copts = ['-O', '4', '-K', 'SIZE']
    verbose = False
    while a:
        x = a.pop(0)
        if x == '-o':
            out = os.path.abspath(a.pop(0))
        elif x == '-O':
            copts = a.pop(0).split()
        elif x == '-v':
            verbose = True
    obj = os.path.join(out, 'obj')
    shutil.rmtree(obj, ignore_errors=True)
    os.makedirs(obj)
    env_flags = ['-cpu', 'MB90F549G', '-model', 'MEDIUM', *copts, '-s', 'CODE=LIBCODE']
    os.environ['INC907'] = INC

    def build(name, src, defs, where):
        o = os.path.join(where, name + '.obj')
        orig = src
        if src.endswith('.asm'):
            run([os.path.join(BIN, 'fasm907'), '-o', o, src], verbose=verbose)
            return o
        if defs:
            c = os.path.join(where, name + '.c')
            with open(c, 'w') as f:
                for k, v in defs.items():
                    f.write(f'#define {k} {v}\n')
                f.write(f'#include "{src}"\n')
            src = c
        else:
            c = os.path.join(where, name + '.c')
            shutil.copy(src, c)
            src = c
        s = os.path.join(where, name + '.asm')
        flags = env_flags + OPTIONS.get(os.path.splitext(os.path.basename(orig))[0], [])
        run([os.path.join(BIN, 'fcc907'), *flags, '-I', os.path.dirname(orig), '-S', os.path.basename(src), '-o', s], cwd=where, verbose=verbose)
        run([os.path.join(BIN, 'fasm907'), '-o', o, s], verbose=verbose)
        return o

    objs = [build(n, s, d, obj) for n, s, d in units()]
    objs.append(build('rtl907', os.path.join(HERE, 'rtl907.asm'), None, obj))
    lib = os.path.join(out, 'lib905m.lib')
    if os.path.exists(lib):
        os.remove(lib)
    run([os.path.join(BIN, 'flib907'), lib, '-a', ','.join(objs)], verbose=verbose)

    ioobj = os.path.join(out, 'objio')
    shutil.rmtree(ioobj, ignore_errors=True)
    os.makedirs(ioobj)
    if os.path.isdir(LIBIO):
        ios = [build(os.path.splitext(f)[0], os.path.join(LIBIO, f), None, ioobj)
               for f in sorted(os.listdir(LIBIO)) if f.endswith(('.c', '.asm'))]
        iolib = os.path.join(out, 'lib905mif.lib')
        if os.path.exists(iolib):
            os.remove(iolib)
        run([os.path.join(BIN, 'flib907'), iolib, '-a', ','.join(ios)], verbose=verbose)
    build('start907', os.path.join(HERE, 'start907.asm'), None, out)
    # the MCU's I/O registers (include/mb90540.h), each at its address
    build('mb90540', os.path.join(HERE, 'io', 'mb90540.asm'), None, out)
    print(f'{len(objs)} modules in {lib}')


if __name__ == '__main__':
    main()
