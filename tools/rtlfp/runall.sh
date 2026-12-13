#!/bin/bash
# Differential test of asm/lib/rtlfp against lib905m.lib: every data set,
# linked with each library and run in the emulator; SAME means identical
# output. Needs SOFTUNE and F2RUN (see fprt.py). Work files go to $1
# (default ./work-rtlfp).
set -u
H=$(cd "$(dirname "$0")" && pwd)
W=${1:-$PWD/work-rtlfp}
mkdir -p "$W/gen"
export FPRT_WORK=$W
G=$W/gen
python3 "$H/gen_s.py" 11 100 "$G/s1.c"
python3 "$H/gen_s.py" 12 500 "$G/s2.c"
python3 "$H/gen_op.py" 13 1500 + "$G/o_add.c"
python3 "$H/gen_op.py" 14 1500 '*' "$G/o_mul.c"
python3 "$H/gen_op.py" 15 1500 / "$G/o_div.c"
python3 "$H/gen_d.py" 1 300 "$G/d1.c"
python3 "$H/gen_d.py" 7 800 "$G/dstress.c" stress
python3 "$H/gen_dround.py" 5 1500 "$G/dround.c"
python3 "$H/gen_dadd.py" 3 1500 "$G/dadd.c"
python3 "$H/gen_dspec.py" "$G/dspec.c"
python3 "$H/gen_dcf.py" "$G/dcf" 8
for t in "$H"/fixed/*.c "$G"/*.c "$H"/fixed/*.asm; do
  printf "%-12s " "$(basename "$t")"; timeout 1800 "$H/fprt.py" "$t" 2>&1 | tail -1
done
for p in 0 1 2 3 4 5 6 7; do timeout 1800 "$H/fprt.py" "$G/dcf$p.asm" > /dev/null 2>&1; done
python3 - "$W" "$G" <<'PY'
import json, sys
w, g = sys.argv[1], sys.argv[2]
tot = bad = 0
for p in range(8):
    out = lambda k: bytes.fromhex(([l for l in open(f'{w}/dcf{p}/{k}.out') if l.startswith('OUT')] or ['OUT '])[0][4:].strip())
    o, u = out('orig'), out('ours')
    n = len(json.load(open(f'{g}/dcf{p}.asm.json')))
    tot += n
    bad += sum(len(o) < 3 * n or len(u) < 3 * n or o[3 * k + 2] != u[3 * k + 2] for k in range(n))
print('dcf (FCMPL/FTESTL flags) %d cases, %d differ' % (tot, bad))
PY
