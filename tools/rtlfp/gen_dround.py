#!/usr/bin/env python3
"""Rounding-sensitive double cases: gaps 1..16 with tie patterns, products and quotients near ties."""
import random, sys, json
seed, n, out = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
rng = random.Random(seed)
cases = []
M52 = (1 << 52) - 1
for i in range(n):
    k = i % 3
    ea = rng.randint(900, 1100)
    if k == 0:
        d = rng.randint(1, 16)
        mb = (rng.getrandbits(52) & ~((1 << d) - 1)) | rng.choice([1 << (d - 1), (1 << (d - 1)) - 1, (1 << (d - 1)) + 1, 0, 1, (1 << d) - 1])
        ma = rng.choice([rng.getrandbits(52), M52, M52 - 1, 0, 1])
        a = rng.getrandbits(1) << 63 | ea << 52 | ma
        b = rng.getrandbits(1) << 63 | (ea - d) << 52 | mb & M52
    elif k == 1:
        # small mantissas multiply exactly; pick ones landing near a tie
        x = rng.randint(1, 1 << 27) | 1; y = rng.randint(1, 1 << 27) | 1
        sa = rng.randint(0, 25); sb = rng.randint(0, 25)
        ma = ((1 << 52) | x << sa) & M52 if x.bit_length() + sa <= 52 else rng.getrandbits(52)
        mb = ((1 << 52) | y << sb) & M52 if y.bit_length() + sb <= 52 else rng.getrandbits(52)
        if rng.random() < .3: mb = M52 - rng.randint(0, 3)
        a = rng.getrandbits(1) << 63 | ea << 52 | ma
        b = rng.getrandbits(1) << 63 | rng.randint(900, 1100) << 52 | mb
    else:
        a = rng.getrandbits(1) << 63 | ea << 52 | rng.choice([rng.getrandbits(52), M52, 0, 1, 1 << 51])
        b = rng.getrandbits(1) << 63 | rng.randint(900, 1100) << 52 | rng.choice([rng.getrandbits(52), M52, 0, 1, 3 << 50, 1 << 51])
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
        r = a + b; od(); r = a - b; od(); r = a * b; od(); r = a / b; od();
    }
    halt();
}
''' % n)
