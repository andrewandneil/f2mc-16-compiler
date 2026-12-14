#!/usr/bin/env python3
"""Random C programs with float and double arithmetic, for differential runs
(tools/fuzz/fpfuzz.py): each program writes its results to the emulator's
output port through tools/rtlfp/t.h and halts.

genf.py SEED OUT.c
"""
import random
import sys

FT = ('float', 'double')
IT = ('int', 'long', 'unsigned', 'char', 'unsigned char')


class Gen:
    def __init__(self, seed):
        self.r = random.Random(seed)
        self.funcs = []          # (name, rtype)

    def const(self, t):
        r = self.r
        k = r.randrange(6)
        if k == 0:
            v = str(r.randrange(0, 200))
            return v + ('.0f' if t == 'float' else '.0')
        if k == 1:
            v = r.choice(['0.5', '1.5', '0.25', '2.0', '10.0', '0.1', '3.14159', '1e3', '1e-3', '255.0', '65536.0',
                          '0.0', '1.0', '100.5', '7.75', '1e10', '1e-10', '0.3333'])
        elif k == 2:
            v = '%.6g' % r.uniform(-1000, 1000)
            if 'e' not in v and '.' not in v:
                v += '.0'
        elif k == 3:
            v = '%.9g' % (r.uniform(-1, 1) * 10 ** r.randrange(-6, 7))
            if 'e' not in v and '.' not in v:
                v += '.0'
        else:
            v = '%d.%d' % (r.randrange(0, 50), r.randrange(0, 100))
        if v.startswith('-'):
            v = '(' + v + ('f' if t == 'float' else '') + ')'
            return v
        return v + ('f' if t == 'float' else '')

    def ileaf(self, env):
        r = self.r
        k = r.randrange(5)
        if k == 0:
            return str(r.randrange(-20, 100))
        if k == 1 and env['ints']:
            return r.choice(env['ints'])
        if k == 2:
            return r.choice(['gi', 'gl', 'gu', 'gc', 'gs.i', 'k'])
        if k == 3:
            return '(int)' + self.fexpr(r.choice(FT), env, 1, conv=True)
        return 'k'

    def iexpr(self, env, d):
        r = self.r
        if d <= 0 or r.random() < 0.4:
            return self.ileaf(env)
        k = r.randrange(6)
        a, b = self.iexpr(env, d - 1), self.iexpr(env, d - 1)
        if k == 0:
            return '(%s %s %s)' % (a, r.choice('+-&|^'), b)
        if k == 1:
            t = r.choice(FT)
            return '(%s %s %s)' % (self.fexpr(t, env, d - 1), r.choice(['<', '<=', '>', '>=', '==', '!=']),
                                   self.fexpr(r.choice(FT), env, d - 1))
        if k == 2:
            return '(!%s)' % self.fexpr(r.choice(FT), env, d - 1)
        if k == 3:
            return '(%s %s %s)' % (self.fexpr(r.choice(FT), env, d - 1), r.choice(['&&', '||']),
                                   self.fexpr(r.choice(FT), env, d - 1))
        if k == 4:
            return '((%s)%s)' % (r.choice(IT), self.fexpr(r.choice(FT), env, d - 1, conv=True))
        return '(%s * %d)' % (a, r.randrange(1, 5))

    def fleaf(self, t, env):
        r = self.r
        k = r.randrange(7)
        if k == 0:
            return self.const(t)
        if k == 1 and env[t]:
            return r.choice(env[t])
        if k == 2:
            return r.choice(['gf[%d]' % r.randrange(4), 'gd[%d]' % r.randrange(4), 'gs.f', 'gs.d', '*pf', '*pd',
                             'pf[1]', 'pd[2]', 'gf[k & 3]', 'gd[(k + 1) & 3]', 'ps->f', 'ps->d', 'gff', 'gdd'])
        if k == 3:
            return 'a'
        if k == 4:
            return 'b'
        if k == 5:
            return '(%s)%s' % (t, r.choice(['k', 'gi', 'gl', 'gu', 'gc', 'guc', 'gul', 'gs.i']))
        return r.choice(['a', 'b', self.const(t)])

    def call(self, env):
        n, rt = self.r.choice(self.funcs)
        return '%s(%s, %s, %s)' % (n, self.fexpr('float', env, 0), self.fexpr('double', env, 0), self.ileaf(env))

    def fexpr(self, t, env, d, conv=False):
        r = self.r
        if d <= 0 or r.random() < 0.3:
            e = self.fleaf(t, env)
        else:
            k = r.randrange(10)
            if k <= 4:
                op = r.choice('+-*/') if k < 4 else '*'
                y = self.fexpr(r.choice(FT), env, d - 1)
                # (the original fails on x - (-y) with doubles: an internal
                # error in create_rn_inf; not generated)
                if op == '-' and y.startswith('(-'):
                    op = '+'
                e = '(%s %s %s)' % (self.fexpr(t, env, d - 1), op, y)
            elif k == 5:
                x = self.fexpr(t, env, d - 1)
                # (nor on -(-y))
                e = x if x.startswith('(-') else '(-%s)' % x
            elif k == 6:
                e = '(%s ? %s : %s)' % (self.iexpr(env, d - 1), self.fexpr(t, env, d - 1), self.fexpr(t, env, d - 1))
            elif k == 7:
                e = '((%s)%s)' % (t, self.fexpr(r.choice(FT), env, d - 1))
            elif k == 8:
                e = '((%s)%s)' % (t, self.iexpr(env, d - 1))
            else:
                e = self.fleaf(t, env)
        return e

    def lvalue(self, t, env):
        r = self.r
        k = r.randrange(5)
        if k <= 1 and env[t]:
            return r.choice(env[t])
        if t == 'float':
            return r.choice(['gf[%d]' % r.randrange(4), 'gs.f', '*pf', 'gf[k & 3]', 'ps->f', 'gff'])
        return r.choice(['gd[%d]' % r.randrange(4), 'gs.d', '*pd', 'gd[(k + 2) & 3]', 'ps->d', 'gdd'])

    def stmt(self, env, d):
        r = self.r
        k = r.randrange(12)
        t = r.choice(FT)
        if k <= 4:
            return '%s = %s;' % (self.lvalue(t, env), self.fexpr(t, env, 3))
        if k == 5:
            op, y = r.choice('+-*/'), self.fexpr(r.choice(FT), env, 2)
            if op == '-' and y.startswith('(-'):
                op = '+'
            return '%s %s= %s;' % (self.lvalue(t, env), op, y)
        if k == 6 and d > 0:
            return 'if (%s) { %s } else { %s }' % (self.iexpr(env, 2), self.stmt(env, d - 1), self.stmt(env, d - 1))
        if k == 7 and d > 0:
            return 'if (%s) { %s }' % (self.fexpr(t, env, 2), self.stmt(env, d - 1))
        if k == 8 and d > 0:
            return 'for (j = 0; j < %d; j++) { %s }' % (r.randrange(1, 4), self.stmt(env, d - 1))
        if k == 9:
            return '%s = %s;' % (r.choice(['gi', 'gl', 'gu', 'gc', 'gs.i', 'guc', 'gul']),
                                 self.fexpr(t, env, 2, conv=True))
        if k == 11 and self.funcs:
            return '%s = %s;' % (self.lvalue(t, env), self.call(env))
        if k == 10 and env[t]:
            return '%s%s;' % (r.choice(env[t]), r.choice(['++', '--']))
        return '%s = %s;' % (self.lvalue(t, env), self.fexpr(t, env, 2))

    def func(self, i):
        r = self.r
        rt = r.choice(['float', 'double', 'int', 'long'])
        name = 'f%d' % i
        env = {'float': [], 'double': [], 'ints': []}
        decl = []
        for v in range(r.randrange(1, 4)):
            t = r.choice(FT)
            nm = 'x%d' % v
            decl.append('    %s %s = %s;' % (t, nm, self.fexpr(t, env, 1)))
            env[t].append(nm)
        body = [self.stmt(env, 2) for _ in range(r.randrange(2, 6))]
        if rt in FT:
            ret = self.fexpr(rt, env, 3)
        else:
            ret = self.iexpr(env, 2)
        lines = ['%s %s(float a, double b, int k)' % (rt, name), '{', '    int j;'] + decl
        lines += ['    ' + s for s in body] + ['    return %s;' % ret, '}']
        self.funcs.append((name, rt))
        return lines

    def program(self, nf):
        r = self.r
        out = ['#include "t.h"',
               'struct S { char c; float f; double d; int i; };',
               'float gf[4] = { %s, %s, %s, %s };' % tuple(self.const('float') for _ in range(4)),
               'double gd[4] = { %s, %s, %s, %s };' % tuple(self.const('double') for _ in range(4)),
               'float gff = %s; double gdd = %s;' % (self.const('float'), self.const('double')),
               'int gi = %d; long gl = %dL; unsigned gu = %du; char gc = %d; unsigned char guc = %d; unsigned long gul = %dUL;'
               % (r.randrange(-30000, 30000), r.randrange(-2 ** 31, 2 ** 31), r.randrange(65536), r.randrange(-128, 128),
                  r.randrange(256), r.randrange(2 ** 32)),
               'struct S gs = { 3, %s, %s, %d };' % (self.const('float'), self.const('double'), r.randrange(-100, 100)),
               'float *pf = &gf[1]; double *pd = &gd[0]; struct S *ps = &gs;', '']
        for i in range(nf):
            out += self.func(i) + ['']
        out += ['void main(void)', '{', '    float rf; double rd; int ri; long rl;']
        for name, rt in self.funcs:
            for _ in range(2):
                args = '%s, %s, %d' % (self.const('float'), self.const('double'), r.randrange(-5, 20))
                v = {'float': 'rf', 'double': 'rd', 'int': 'ri', 'long': 'rl'}[rt]
                n = {'float': 4, 'double': 8, 'int': 2, 'long': 4}[rt]
                out.append('    tag(%d); %s = %s(%s); obuf(&%s, %d);' % (int(name[1:]), v, name, args, v, n))
        out += ['    tag(0xFF);', '    obuf(gf, sizeof gf); obuf(gd, sizeof gd); obuf(&gs, sizeof gs);',
                '    obuf(&gff, 4); obuf(&gdd, 8); ow(gi); ol(gl); ow(gu); ob(gc); ob(guc); ol(gul);',
                '    halt();', '}', '']
        return '\n'.join(out)


if __name__ == '__main__':
    seed = int(sys.argv[1])
    nf = int(sys.argv[3]) if len(sys.argv) > 3 else 6
    open(sys.argv[2], 'w').write(Gen(seed).program(nf))
