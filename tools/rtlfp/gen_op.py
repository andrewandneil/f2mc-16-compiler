#!/usr/bin/env python3
"""Driver for one binary single-precision operation on N pairs (normal
operands, chosen to stress rounding): gen_op.py SEED N OP OUT"""
import random, sys, json
seed, n, op, out = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3], sys.argv[4]
rng = random.Random(seed)
cases = []
for i in range(n):
    ea = rng.randint(110, 150)
    d = rng.choice([0, 0, 1, 1, 2, 3, rng.randint(0, 30)])
    eb = ea - d if rng.random() < 0.8 else rng.randint(110, 150)
    ma, mb = rng.getrandbits(23), rng.getrandbits(23)
    if rng.random() < 0.3: ma = (1 << 23) - 1 - rng.randint(0, 3)
    if rng.random() < 0.3: mb = rng.choice([0, 1, 2, (1 << 23) - 1, 1 << 22, (1 << 22) + 1])
    sa, sb = rng.getrandbits(1), rng.getrandbits(1)
    cases.append((sa << 31 | ea << 23 | ma, sb << 31 | eb << 23 | mb))
json.dump(cases, open(out + '.json', 'w'))
T = {'+': 'a + b', '-': 'a - b', '*': 'a * b', '/': 'a / b'}[op]
with open(out, 'w') as f:
    f.write('#include "t.h"\n')
    f.write('static const unsigned long CA[%d] = {%s};\n' % (n, ','.join('0x%08lXUL' % a for a, b in cases)))
    f.write('static const unsigned long CB[%d] = {%s};\n' % (n, ','.join('0x%08lXUL' % b for a, b in cases)))
    f.write('float a, b, r;\nvoid main(void) {\n    int k;\n    for (k = 0; k < %d; k++) {\n        *(unsigned long *)&a = CA[k]; *(unsigned long *)&b = CB[k];\n        r = %s; ol(*(unsigned long *)&r);\n    }\n    halt();\n}\n' % (n, T))
