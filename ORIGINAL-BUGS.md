# Bugs in the original toolchain

These are places where Softune's own compiler (FCC907S V30L10) or its C
library gives a wrong result. To stay byte-identical, our compiler and library
reproduce each one. A later variant that is "the same, but correct" can fix
them. Each entry says where the bug shows, what goes wrong, whether we
currently match it and which switch turns our copy off, and what the correct
code would be.

Add new findings here as they turn up: from the fuzzer (`tools/fuzz/`), the
probes, or the library's emulator runs.

## Compiler

### 1. `a || a` and `a && a` are always 1 (-O 1 and up)
- **Wrong:** when the same object is read on both sides, the value of
  `a || a` and of `a && a` is taken as 1, whatever `a` holds. For example,
  `i = j || j;` stores 1, and in `i = i && x; ... i = i || i;` the first
  statement is dropped. The labels the dropped code would have used are
  still used up.
- **Right:** as a branch test (`if (j || j)`) the original compiles it
  correctly, as a test of `j` alone. The value should be the same: `j != 0`.
- **Ours:** matched on the `float` branch (rule NOLVSAME, which turns it
  off); see FLOAT-NOTES.md §3a. Probes i08_oror, d08_temps f4.

### 2. A shift count overwrites a live long in RL2 (fuzzer, 2026-12-09)
- **Wrong:** in `((gl << 5) * (gul / (gul | 1))) * ((s.l << 11) << 12)`
  (gl and gul long globals, s.l a long member), the original holds the first
  product in RL2, then loads the shift count with `MOV R0, #11`. R0 is the
  low byte of RW4, which is the low word of RL2, so the product is
  corrupted.
- **Right:** keep the product somewhere the shift count does not overlap,
  or load the count after the product is used.
- **Ours:** not known whether we reproduce it; check with
  tools/fuzz/diffrun.py before changing anything.

## C library

These are deviations recorded by the runtime-library work in asm/LIB-NOTES.md.
Our library follows the C standard here, not the original.

### 3. `atexit` overflows its table after 22 functions
- **Wrong:** the original always returns 0, but its table holds 22
  entries. From the 23rd call on, it overwrites whatever data follows. What
  gets overwritten differs by memory model.
- **Right:** hold at least 32 (the standard's minimum), and return
  non-zero when full.
- **Ours:** correct (32 entries). Probes ex1_22, ex1_23, ex1_24 show the
  difference.

### 4. `fgets(s, n, f)` writes one byte past the array
- **Wrong:** the original reads n characters and stores the NUL at
  `s[n]`, beyond the array.
- **Right:** read at most n-1 characters, so the NUL fits in `s[n-1]`.
- **Ours:** correct. Probes st4, st5.

## For the modified variant

A single option (for example `-K FIXBUGS`, which the original does not have)
could turn off every compiler entry above that we reproduce, so the default
stays byte-identical. Library entries are already correct in ours, so they
need nothing.
