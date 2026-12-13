#!/usr/bin/env python3
"""Add/sub driver over every exponent gap class: gen_dadd.py SEED N OUT"""
import random, sys, json
seed, n, out = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
rng = random.Random(seed)
cases = []
for i in range(n):
    ea = rng.randint(1, 2046)
    k = rng.random()
    if k < 0.4: d = rng.randint(0, 70)
    elif k < 0.7: d = rng.choice([256, 512, 768, 1024, 1280, 1536, 1792]) + rng.randint(-8, 70)
    else: d = rng.randint(0, 2045)
    eb = ea - d
    if eb < 1:
        eb = rng.randint(1, 2046); ea = min(2046, eb + d) if rng.random() < .5 else ea
    ma = rng.choice([rng.getrandbits(52), (1 << 52) - 1 - rng.randint(0, 5), rng.randint(0, 5)])
    mb = rng.choice([rng.getrandbits(52), (1 << 52) - 1 - rng.randint(0, 5), rng.randint(0, 5), 1 << 51])
    a = rng.getrandbits(1) << 63 | ea << 52 | ma
    b = rng.getrandbits(1) << 63 | eb << 52 | mb
    if rng.random() < .5: a, b = b, a
    cases.append((a, b))
json.dump(cases, open(out + '.json', 'w'))
def arr(nm, l): return 'static const unsigned long %s[%d] = {%s};\n' % (nm, 2 * len(l), ','.join('0x%08lXUL,0x%08lXUL' % (x & 0xFFFFFFFF, x >> 32) for x in l))
with open(out, 'w') as f:
    f.write('#include "t.h"\n' + arr('CA', [a for a, b in cases]) + arr('CB', [b for a, b in cases]))
    f.write('''double a, b, r;
static void od(void) { obuf(&r, 8); }
void main(void) {
    int k;
    for (k = 0; k < %d; k++) {
        ((unsigned long *)&a)[0] = CA[2 * k]; ((unsigned long *)&a)[1] = CA[2 * k + 1];
        ((unsigned long *)&b)[0] = CB[2 * k]; ((unsigned long *)&b)[1] = CB[2 * k + 1];
        r = a + b; od();
        r = a - b; od();
    }
    halt();
}
''' % n)
