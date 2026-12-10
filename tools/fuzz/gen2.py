import random, sys
seed = int(sys.argv[1]); random.seed(seed)
nf = int(sys.argv[2]) if len(sys.argv) > 2 else 40
W = ['gi', 'gu', 'pi', 'lp[1]', 'ai[gi&3]', 'ai[2]', 's.w', 'sp->w', 'sa[gu&1].w', '*ip']
B = ['gc', 'guc', 'ac[gu&3]', 's.b', 'sp->b']
L = ['gl', 'gul', 'al[gi&1]', 's.l', 'sp->l']
CALLS = ['fw({})', 'fw2({}, {})', 'fl({})']
def word(d):
    r = random.random()
    if d <= 0 or r < 0.25:
        return random.choice(W + B + [str(random.randint(0, 300))])
    op = random.choice(['+', '-', '*', '/', '%', '&', '|', '^', '<<', '>>', 'call', 'tern', 'cmp', 'cast', 'neg'])
    if op == 'call':
        c = random.choice(CALLS[:2])
        if c.count('{}') == 1:
            return 'fw(%s)' % word(d - 1)
        return 'fw2(%s, %s)' % (word(d - 1), word(d - 1))
    if op == 'tern':
        return '(%s ? %s : %s)' % (word(d - 1), word(d - 1), word(d - 1))
    if op == 'cmp':
        return '(%s %s %s)' % (word(d - 1), random.choice(['<', '>', '==', '!=', '<=', '>=']), word(d - 1))
    if op == 'cast':
        return '(int)(%s)' % lng(d - 1)
    if op == 'neg':
        return '(-%s)' % word(d - 1)
    if op in ('/', '%'):
        return '(%s %s (%s | 1))' % (word(d - 1), op, word(d - 1))
    if op in ('<<', '>>'):
        return '(%s %s (%s & 7))' % (word(d - 1), op, word(d - 1))
    return '(%s %s %s)' % (word(d - 1), op, word(d - 1))
def lng(d):
    r = random.random()
    if d <= 0 or r < 0.3:
        return random.choice(L + ['(long)' + random.choice(W + B)])
    op = random.choice(['+', '-', '*', '/', '&', '|', 'call', 'shl'])
    if op == 'call':
        return 'fl(%s)' % word(d - 1)
    if op == '/':
        return '(%s / (%s | 1))' % (lng(d - 1), lng(d - 1))
    if op == 'shl':
        return '(%s << %d)' % (lng(d - 1), random.randint(1, 20))
    return '(%s %s %s)' % (lng(d - 1), op, lng(d - 1))
print('''struct S { int w; char b; long l; };
int gi; unsigned gu; char gc; unsigned char guc; long gl; unsigned long gul;
int ai[4]; char ac[4]; long al[2]; struct S s, *sp, sa[2]; int *ip; int *lp;
int fw(int); int fw2(int, int); long fl(int);''')
for i in range(nf):
    k = random.random()
    if k < 0.5:
        print('int t%d(int pi) { return %s; }' % (i, word(2)))
    elif k < 0.75:
        print('long t%d(int pi) { return %s; }' % (i, lng(2)))
    else:
        dst = random.choice(['gi', 'ai[gu&3]', 'sp->w', 'sa[gi&1].w', '*ip', 'gc', 'ac[pi&3]'])
        print('void t%d(int pi) { %s %s %s; }' % (i, dst, random.choice(['=', '+=', '-=', '*=', '|=']), word(2)))
