#!/usr/bin/env python3
"""Builds the runtime libraries with our own tools.

  mklib.py [-o DIR] [-m small|medium|compact|large] [-O "COMPILER OPTIONS"] [-v]

Writes DIR/lib905m.lib (the C library and the compiler's helpers) and
DIR/lib905mif.lib (low-level I/O for the emulator/simulator: see
LIB-NOTES.md), plus DIR/start907.obj and DIR/mb90540.obj; with -m small,
compact or large, lib905s.lib, lib905sif.lib and start907s.obj (c, l). DIR defaults to target/lib
in the repository. Each C source is compiled by fcc907 with our headers
(include/), assembled by fasm907, and added to the library by flib907.
"""
import os, re, subprocess, sys, shutil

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
# (asm/LIB-NOTES.md, "Compiler issues found")
OPTIONS = {}
# math.h's functions rely on exact sums and products of doubles (Knuth's
# two-sum, Dekker's split), which -O 4 breaks: it reassociates floating-point
# additions, as FCC907S -O 4 does, and folds c - (c - a) to a
for _m in ('_mdd', '_mexp', '_mlog', '_mtrig', '_matan', '_masin', 'acos', 'asin',
           'atan', 'atan2', 'cos', 'sin', 'tan', 'cosh', 'sinh', 'tanh', 'exp',
           'log', 'log10', 'pow', 'sqrt'):
    OPTIONS[_m] = ['-O', '1']
# far data only (compact, large)
FAR_OPTIONS = {}


def run(cmd, cwd=None, verbose=False):
    if verbose:
        print(' '.join(cmd))
    r = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, encoding='latin-1')
    if r.returncode != 0 or 'E4' in r.stdout + r.stderr:
        sys.stderr.write(' '.join(cmd) + '\n' + r.stdout + r.stderr)
        sys.exit(1)
    return r.stdout + r.stderr


def units(far_data):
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
            if base not in IN_RTL or far_data:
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


MODELS = {'small': (True, False), 'medium': (False, False),
          'compact': (True, True), 'large': (False, True)}   # near code, far data


def variant(text, near_code, far_data):
    """One model's version of an assembler source. The sources are written
    for far code; markers choose the rest:
      a line ending ;@far          far code only
      a line starting ;@near       near code only (the marker removed)
      ;@nd-begin ... ;@nd-end      near data only
      a line starting ;@fd         far data only (the marker removed)
    so the source itself, assembled as it is, is the medium model's.
      ;@near-calls                 from here, for near code: RETP becomes
                                   RET, CALLP to a C function CALL, and
                                   stack arguments (@RW3+4 and up) move
                                   down by 2, the return address being a
                                   word shorter"""
    out, calls, skip = [], False, False
    for line in text.split('\n'):
        t = line.strip()
        if t == ';@nd-begin':
            skip = far_data
            continue
        if t == ';@nd-end':
            skip = False
            continue
        if skip:
            continue
        if line.startswith(';@fd'):
            if not far_data:
                continue
            line = line[len(';@fd'):]
        if t.endswith(';@far') and near_code:
            continue
        if line.startswith(';@near-calls'):
            calls = near_code
            continue
        if line.startswith(';@near'):
            if not near_code:
                continue
            line = line[len(';@near'):]
        if calls:
            line = re.sub(r'\bRETP\b', 'RET', line)
            line = re.sub(r'\bCALLP(\s+)_', r'CALL\1_', line)
            line = re.sub(r'@RW3\+(\d+)', lambda m: '@RW3+%d' % (int(m.group(1)) - 2 if int(m.group(1)) >= 4 else int(m.group(1))), line)
        out.append(line)
    return '\n'.join(out)


def main():
    a = sys.argv[1:]
    out = os.path.join(ROOT, 'target', 'lib')
    copts = None
    verbose = False
    model = 'medium'
    while a:
        x = a.pop(0)
        if x == '-o':
            out = os.path.abspath(a.pop(0))
        elif x == '-O':
            copts = a.pop(0).split()
        elif x == '-v':
            verbose = True
        elif x == '-m':
            model = a.pop(0).lower()
    if model not in MODELS:
        sys.exit('mklib.py: model small, medium, compact or large')
    near_code, far_data = MODELS[model]
    if copts is None:
        copts = ['-O', '4', '-K', 'SIZE']
    m = model[0]
    sfx = '' if m == 'm' else '_' + m
    obj = os.path.join(out, 'obj' + sfx)
    shutil.rmtree(obj, ignore_errors=True)
    os.makedirs(obj)
    # neither compiler predefines a macro for the model: the library's own
    # sources learn of far data from _FARDATA (_heap.h)
    env_flags = ['-cpu', 'MB90F549G', '-model', model.upper(), *copts, '-s', 'CODE=LIBCODE',
                 *(['-D', '_FARDATA'] if far_data else [])]
    os.environ['INC907'] = INC

    def build(name, src, defs, where):
        o = os.path.join(where, name + '.obj')
        orig = src
        if src.endswith('.asm'):
            a = os.path.join(where, name + '.asm')
            text = variant(open(src).read(), near_code, far_data)
            with open(a, 'w') as f:
                f.write(text)
            src = a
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
        mod = os.path.splitext(os.path.basename(orig))[0]
        flags = env_flags + OPTIONS.get(mod, []) + (FAR_OPTIONS.get(mod, []) if far_data else [])
        run([os.path.join(BIN, 'fcc907'), *flags, '-I', os.path.dirname(orig), '-S', os.path.basename(src), '-o', s], cwd=where, verbose=verbose)
        run([os.path.join(BIN, 'fasm907'), '-o', o, s], verbose=verbose)
        return o

    objs = [build(n, s, d, obj) for n, s, d in units(far_data)]
    objs.append(build('rtl907', os.path.join(HERE, 'rtl907.asm'), None, obj))
    # the floating-point helpers: called with CALLP in every model, so the
    # medium-model objects serve all four (rtlfpc.asm is generated from
    # rtlfpc.c by asm/tools/mkrtlfp.sh)
    for f in ('rtlfp', 'rtlfpc'):
        objs.append(build(f, os.path.join(HERE, f + '.asm'), None, obj))
    lib = os.path.join(out, f'lib905{m}.lib')
    if os.path.exists(lib):
        os.remove(lib)
    run([os.path.join(BIN, 'flib907'), lib, '-a', ','.join(objs)], verbose=verbose)

    ioobj = os.path.join(out, 'objio' + sfx)
    shutil.rmtree(ioobj, ignore_errors=True)
    os.makedirs(ioobj)
    if os.path.isdir(LIBIO):
        ios = [build(os.path.splitext(f)[0], os.path.join(LIBIO, f), None, ioobj)
               for f in sorted(os.listdir(LIBIO)) if f.endswith(('.c', '.asm'))]
        iolib = os.path.join(out, f'lib905{m}if.lib')
        if os.path.exists(iolib):
            os.remove(iolib)
        run([os.path.join(BIN, 'flib907'), iolib, '-a', ','.join(ios)], verbose=verbose)
    build('start907' if m == 'm' else 'start907' + m, os.path.join(HERE, 'start907.asm'), None, out)
    # the MCU's I/O registers (include/mb90540.h), each at its address
    build('mb90540', os.path.join(HERE, 'io', 'mb90540.asm'), None, out)
    print(f'{len(objs)} modules in {lib}')


if __name__ == '__main__':
    main()
