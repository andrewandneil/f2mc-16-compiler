# rtlfp: differential tests of the floating-point helpers

Checks `asm/lib/rtlfp.asm` and `rtlfpc.asm` against Softune's `lib905m.lib`
without reading the library: each driver is compiled once by our fcc907,
linked once with the original library (FASM907S/FLNK907S/F2MS under Wine)
and once with ours (fasm907/flnk907/f2ms), and both images are run from
reset in an F2MC-16LX emulator. The drivers write their results to an output
port; `SAME` means the two runs wrote the same bytes.

```sh
SOFTUNE=/path/to/softune F2RUN=/path/to/emulator tools/rtlfp/runall.sh [WORKDIR]
```

`F2RUN` is an emulator that runs an S-record image from reset, writes bytes
stored to FFF0H, stops at a store to FFF2H and can report calls to named
symbols (`-watch NAME=ADDR`).

- `fprt.py`: build and run one driver (`.c` or `.asm`) with both libraries.
- `gen_s.py`, `gen_op.py`: single-precision drivers (random and edge
  operands; rounding-heavy operands for one operation).
- `gen_d.py`, `gen_dadd.py`, `gen_dround.py`, `gen_dspec.py`: double drivers
  (broad and stress cases; every exponent gap for add; near-tie products and
  quotients; the special-value matrix).
- `gen_dcf.py`: FCMPL/FTESTL condition codes, entered with CCR 00H and 1FH.
- `gen_hflags.py`: the carry every other helper leaves, entered with CCR 00H
  and 1FH; `gen_hflags.py --check SEED...` compares ours with lib905m.lib
  (the carry only: FCMP and FCMPL keep it on two zeros).
- `fixed/`: hand-made drivers (single special matrix, conversions, zero
  exponents, add carries, FCMP/FTEST flags, two small programs).
- `sp.py`, `dp.py`: the fitted models of the original's single and double
  arithmetic in Python, from which `asm/lib/rtlfpc.c` was written.
