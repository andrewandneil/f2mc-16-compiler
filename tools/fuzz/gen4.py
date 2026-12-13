"""Random C for the -O 3/-O 4 loop transforms: counted loops (with and
without break), while (v > 0) { ..; v--; }, loops with no init, row
products x*k in loops, comma loop starts, byte n-- loops, struct fields
copied to globals, volatile compares.  One function per line (diffrun).

gen4.py SEED [N]
"""
import random, sys
seed = int(sys.argv[1]); random.seed(seed)
nf = int(sys.argv[2]) if len(sys.argv) > 2 else 30
R = random.randint
C = random.choice

GW = ['gi', 'gu', 'ai[gu&3]', 's.w', 'sp->w', 'aw[gi&15]', 'st.w']
GB = ['gc', 'guc', 'ac[gi&3]', 's.b', 'sp->b', 'ab[guc&15]', 'st.a', 'st.b', 'n8']


def leaf(iv=None):
    xs = GW + GB + [str(R(0, 40))]
    if iv:
        xs += [iv] * 3
    return C(xs)


def ex(d, iv=None):
    if d <= 0 or random.random() < 0.3:
        return leaf(iv)
    op = C(['+', '-', '*', '&', '|', '^', 'row', 'row', 'cmp', 'tern', 'call', 'sh'])
    if op == 'row':
        return '(%s * %d)' % (leaf(iv), C([2, 3, 4, 5, 6, 8, 10, 12, 20]))
    if op == 'cmp':
        return '(%s %s %s)' % (ex(d - 1, iv), C(['<', '>', '==', '!=', '<=', '>=']), ex(d - 1, iv))
    if op == 'tern':
        return '(%s ? %s : %s)' % (ex(d - 1, iv), ex(d - 1, iv), ex(d - 1, iv))
    if op == 'call':
        return 'fw(%s)' % ex(d - 1, iv)
    if op == 'sh':
        return '(%s %s %d)' % (ex(d - 1, iv), C(['<<', '>>']), R(1, 4))
    return '(%s %s %s)' % (ex(d - 1, iv), op, ex(d - 1, iv))


def dst(iv=None):
    xs = ['gi', 'gu', 'gc', 'guc', 's.w', 's.b', 'sp->w', 'st.a', 'st.w', 'n8']
    if iv:
        xs += ['aw[%s & 15]' % iv, 'ab[%s & 15]' % iv, 'ai[%s & 3]' % iv, 'ac[(%s + 1) & 3]' % iv,
               'aw[(%s * %d) & 15]' % (iv, C([2, 3, 5]))]
    return C(xs)


def stmt(iv=None, d=2):
    k = random.random()
    if k < 0.45:
        return '%s %s %s;' % (dst(iv), C(['=', '=', '+=', '-=', '|=', '^=']), ex(d, iv))
    if k < 0.6:
        return 'if (%s) %s' % (ex(1, iv), stmt(iv, d - 1))
    if k < 0.7:
        return 'if (vc %s %d) %s = %s; else %s = vc;' % (C(['==', '!=', '<', '>']), R(0, 9), dst(iv), ex(1, iv), dst(iv))
    if k < 0.8:
        # struct fields copied to globals
        return C(['gi = st.w; gc = st.a;', 'gu = sp->w; guc = sp->b;', 'n8 = st.b; gi = s.w + n8;', 'st.w = gi; st.a = gc;'])
    if k < 0.9:
        return '%s = %s * %d;' % (dst(iv), leaf(iv), C([3, 5, 6, 10, 14]))
    return 'fw(%s);' % ex(1, iv)


def body(iv, n):
    return ' '.join(stmt(iv) for _ in range(n))


def brk(iv):
    return 'if (%s) break;' % C(['%s == %d' % (iv, R(1, 12)), '%s > %d' % (leaf(iv), R(5, 30)), 'vc == %d' % R(0, 4), 'fw(%s) == %d' % (iv, R(1, 9)), '!%s' % leaf(iv)])


def func(i):
    k = R(0, 11)
    ty = C(['int', 'void'])
    ret = ' return %s;' % ex(2, None) if ty == 'int' else ''
    T = C(['int', 'unsigned char', 'char', 'unsigned'])
    n = R(5, 30)
    if k == 0:   # counted loop
        b = body('i', R(1, 3))
        return '%s t%d(int pi) { %s i; for (i = 0; i < %d; i++) { %s } %s}' % (ty, i, T, n, b, ret)
    if k == 1:   # counted with break
        b = body('i', R(1, 2))
        bb = brk('i')
        pre = random.random() < 0.5
        return '%s t%d(int pi) { %s i; for (i = 0; i < %d; i++) { %s %s } gi = i;%s }' % (ty, i, T, n, bb if pre else b, b if pre else bb, ret)
    if k == 2:   # while v > 0 ... v--
        v = C(['pi & 15', 'gc & 7', 'guc', 'st.a & 31', 'gi & 31'])
        return '%s t%d(int pi) { %s v = %s; while (v > 0) { %s v--; } gu = v;%s }' % (ty, i, C(['int', 'char']), v, body('v', R(1, 2)), ret)
    if k == 3:   # no init
        return '%s t%d(int pi) { int i = %s; for (; i < %d; i++) { %s } %s}' % (ty, i, C(['gc & 7', 'pi & 3', 'n8 & 15', '0', '2']), n, body('i', R(1, 2)), ret)
    if k == 4:   # comma start
        return '%s t%d(int pi) { %s i; int j; for (i = 0, j = %s; i < %d; i++, j += %d) { %s } gi = j;%s }' % (ty, i, T, ex(1), n, R(1, 5), body('i', R(1, 2)).replace('gu ', 'j '), ret)
    if k == 5:   # byte n-- loop
        p = C(['ab', 'ac', 'aw'])
        el = C(['*p++ += %d;' % R(1, 9), '*p++ = %s;' % ex(1), 'sum += *p++;', 'sum ^= *p; p++;'])
        pt = 'int' if p == 'aw' else 'unsigned char' if p == 'ab' else 'char'
        return '%s t%d(int pi) { unsigned char n = %s; %s *p = %s; int sum = 0; while (n--) { %s } gi = sum; gc = n;%s }' % (ty, i, C(['guc & 15', 'pi & 3', '6', 'st.b & 7']), pt, p, el, ret)
    if k == 6:   # row products in a counted loop
        return '%s t%d(int pi) { int i; int t = 0; for (i = 0; i < %d; i++) { t += %s * %d; aw[i & 15] = i * %d + %s; } gi = t;%s }' % (ty, i, n, C(['i', 'gi', 'st.w', 'pi']), C([2, 3, 6, 10]), C([2, 4, 6, 12]), leaf(), ret)
    if k == 7:   # while with decrement of a global (the body leaves n8 alone)
        b = body(None, R(1, 2)).replace('n8 =', 'guc =').replace('n8 +=', 'guc +=').replace('n8 -=', 'guc -=').replace('n8 |=', 'guc |=').replace('n8 ^=', 'guc ^=').replace('n8 = st.b;', 'guc = st.b;')
        return '%s t%d(int pi) { n8 = %s; while (n8 > 0) { %s n8--; } %s}' % (ty, i, C(['guc & 7', 'pi & 15', '5']), b, ret)
    if k == 8:   # nested counted loops
        return '%s t%d(int pi) { char i, j; for (i = 0; i < %d; i++) { for (j = 0; j < %d; j++) { %s } %s } %s}' % (ty, i, R(2, 6), R(5, 8), body('j', 1), stmt('i'), ret)
    if k == 9:   # guarded loop on a value
        return '%s t%d(int pi) { int i; int n = %s; if (n > 0) { for (i = 0; i < n; i++) { %s } } gi = n;%s }' % (ty, i, C(['pi & 15', 'gc & 7', 'st.a']), body('i', R(1, 2)), ret)
    if k == 10:  # do-while counted
        return '%s t%d(int pi) { %s i = 0; do { %s i++; } while (i < %d); %s}' % (ty, i, T, body('i', R(1, 2)), n, ret)
    # straight line: store forwarding, field copies, volatile
    return '%s t%d(int pi) { %s %s %s%s }' % (ty, i, stmt(None, 3), stmt(None, 3), stmt(None, 3), ret)


print('''struct S { int w; char b; long l; };
struct T { unsigned char a, b; int w; };
int gi; unsigned gu; char gc; unsigned char guc; long gl; unsigned long gul;
int ai[4]; char ac[4]; long al[2]; struct S s, *sp, sa[2]; int *ip; int *lp;
unsigned char ab[16]; int aw[16]; volatile unsigned char vc; unsigned char n8; struct T st;
int fw(int); int fw2(int, int); long fl(int);
void zz(unsigned char *p){p[0]=0;}''')
for i in range(nf):
    print(func(i))
