#!/usr/bin/env python3
"""Double-precision driver: gen_d.py SEED N OUT [stress]"""
import random, sys, json
seed, n, out = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
stress = len(sys.argv) > 4
rng = random.Random(seed)
edge = [0, 1 << 63, 0x3FF0000000000000, 0xBFF0000000000000, 0x7FF0000000000000, 0xFFF0000000000000, 0x7FF8000000000000,
        0x7FF0000000000001, 0x0000000000000001, 0x000FFFFFFFFFFFFF, 0x0010000000000000, 0x7FEFFFFFFFFFFFFF, 0x41DFFFFFFFC00000,
        0x41E0000000000000, 0xC1E0000000000000, 0x40DFFFC000000000, 0x40E0000000000000, 0x3FE0000000000000, 0x3FF8000000000000,
        0x47EFFFFFE0000000, 0x36A0000000000000, 0x3810000000000000, 0x380FFFFFFFFFFFFF, 0x41F0000000000000, 0x4330000000000000]
def rnd():
    k = rng.random()
    if stress:
        e = rng.randint(1000, 1050)
        m = rng.getrandbits(52)
        if rng.random() < 0.3: m = (1 << 52) - 1 - rng.randint(0, 3)
        return rng.getrandbits(1) << 63 | e << 52 | m
    if k < 0.25: return rng.choice(edge) ^ rng.choice([0, 1 << 63])
    if k < 0.5: return (rng.choice([0x3FF0000000000000, 0x4000000000000000]) + rng.randint(-40, 40)) | rng.choice([0, 1 << 63])
    if k < 0.75: return rng.getrandbits(1) << 63 | rng.randint(900, 1150) << 52 | rng.getrandbits(52)
    return rng.getrandbits(64)
cases = []
for i in range(n):
    a = rnd(); b = rnd()
    if stress:
        if rng.random() < 0.8:
            d = rng.choice([0, 0, 1, 2, 3, rng.randint(0, 60)])
            eb = max(1, (a >> 52 & 0x7FF) - d)
            b = b & ~(0x7FF << 52) | eb << 52
        if rng.random() < 0.3:
            b = b & ~((1 << 52) - 1) | rng.choice([0, 1, 2, (1 << 52) - 1, 1 << 51, (1 << 51) + 1])
    elif rng.random() < 0.2:
        b = (a + rng.randint(-3, 3)) & (1 << 64) - 1 ^ rng.choice([0, 1 << 63])
    cases.append((a, b))
json.dump(cases, open(out + '.json', 'w'))
def arr(nm, l): return 'static const unsigned long %s[%d] = {%s};\n' % (nm, 2 * len(l), ','.join('0x%08lXUL,0x%08lXUL' % (x & 0xFFFFFFFF, x >> 32) for x in l))
with open(out, 'w') as f:
    f.write('#include "t.h"\n' + arr('CA', [a for a, b in cases]) + arr('CB', [b for a, b in cases]))
    f.write('''double a, b, r; float fr; int i; long l; unsigned u; unsigned long ul;
static void od(void) { obuf(&r, 8); }
void main(void) {
    int k;
    for (k = 0; k < %d; k++) {
        ((unsigned long *)&a)[0] = CA[2 * k]; ((unsigned long *)&a)[1] = CA[2 * k + 1];
        ((unsigned long *)&b)[0] = CB[2 * k]; ((unsigned long *)&b)[1] = CB[2 * k + 1];
        r = a + b; od();
        r = a - b; od();
        r = a * b; od();
        r = a / b; od();
        ob((a < b) | (a <= b) << 1 | (a > b) << 2 | (a >= b) << 3 | (a == b) << 4 | (a != b) << 5 | (!a) << 6 | (a ? 1 : 0) << 7);
        i = a; ow(i);
        u = a; ow(u);
        l = a; ol(l);
        ul = a; ol(ul);
        fr = a; ol(*(unsigned long *)&fr);
        i = (int)CB[2 * k]; r = i; od();
        u = (unsigned)CB[2 * k]; r = u; od();
        l = (long)CB[2 * k]; r = l; od();
        ul = CB[2 * k]; r = ul; od();
    }
    halt();
}
''' % n)
