#!/usr/bin/env python3
"""Generates a float driver: N operand pairs (random bit patterns and edge
cases), each put through + - * / compare and conversions; the results go
to the output port.  Also writes the cases to CASES.json."""
import random, struct, sys, json
seed, n, out = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
rng = random.Random(seed)
edge = [0x00000000, 0x80000000, 0x3F800000, 0xBF800000, 0x7F800000, 0xFF800000, 0x7FC00000, 0x7F800001, 0xFFFFFFFF,
        0x00000001, 0x007FFFFF, 0x00800000, 0x80800000, 0x7F7FFFFF, 0xFF7FFFFF, 0x4B000000, 0x4AFFFFFF, 0x4F000000,
        0xCF000000, 0x46FFFE00, 0x47000000, 0xC7000000, 0x3F000000, 0x3FC00000, 0x40200000, 0x4EFFFFFF, 0xCF000001,
        0x5F000000, 0xDF000000, 0x34000000, 0x33800000, 0x33800001]
def rnd():
    k = rng.random()
    if k < 0.25: return rng.choice(edge)
    if k < 0.5:  # near 1
        return (rng.choice([0x3F800000, 0x40000000, 0x3F000000]) + rng.randint(-40, 40)) & 0xFFFFFFFF | rng.choice([0, 0x80000000])
    if k < 0.75:  # moderate exponents
        e = rng.randint(100, 160)
        return rng.choice([0, 1]) << 31 | e << 23 | rng.getrandbits(23)
    return rng.getrandbits(32)
cases = []
for i in range(n):
    a = rnd(); b = rnd()
    if rng.random() < 0.2:  # close values for subtraction
        b = (a + rng.randint(-3, 3)) & 0xFFFFFFFF ^ rng.choice([0, 0x80000000])
    cases.append((a, b))
json.dump(cases, open(out + '.json', 'w'))
with open(out, 'w') as f:
    f.write('#include "t.h"\n')
    f.write('static const unsigned long CA[%d] = {%s};\n' % (n, ','.join('0x%08lXUL' % a for a, b in cases)))
    f.write('static const unsigned long CB[%d] = {%s};\n' % (n, ','.join('0x%08lXUL' % b for a, b in cases)))
    f.write('''float a, b, r; int i; long l; unsigned u; unsigned long ul; double d;
static void of(void) { ol(*(unsigned long *)&r); }
void main(void) {
    int k;
    for (k = 0; k < %d; k++) {
        *(unsigned long *)&a = CA[k];
        *(unsigned long *)&b = CB[k];
        r = a + b; of();
        r = a - b; of();
        r = a * b; of();
        r = a / b; of();
        ob((a < b) | (a <= b) << 1 | (a > b) << 2 | (a >= b) << 3 | (a == b) << 4 | (a != b) << 5 | (!a) << 6);
        i = a; ow(i);
        u = a; ow(u);
        l = a; ol(l);
        ul = a; ol(ul);
        i = (int)CB[k]; r = i; of();
        u = (unsigned)CB[k]; r = u; of();
        l = (long)CB[k]; r = l; of();
        ul = CB[k]; r = ul; of();
        d = a; obuf(&d, 8);
    }
    halt();
}
''' % n)
