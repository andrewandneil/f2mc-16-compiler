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

### 3. A far `NULL` is DTB:0000, not the null pointer (every level)
- **Wrong:** `(void *)0` converted to a far data or function pointer
  becomes the current data bank with offset 0. So `fp = NULL` stores
  DTB:0000, and `fp != NULL` compares against DTB:0000. A pointer that
  really is null (00:0000, for example a zero-initialised static) then
  compares unequal to `NULL` whenever DTB is not 0.
- **Right:** the folded far 0. The original already does this for a plain
  integer 0 (`fp != 0`).
- **Ours:** matched, as NOFARNULL (setting it gives the right code), in
  src/parse.rs `convert()` and the comparison branch. Probe nl1 (t1–t3, t6,
  t9, t10). Seen in public code (alex262 Main.c, PakUart.c,
  canOpenDriver.c).

### 4. A local array's element address made far takes the data bank
- **Wrong:** `&b[i]` for a local array `b`, widened to a far pointer,
  takes its bank from DTB instead of the stack bank. The far address then
  points into the wrong bank whenever DTB is not the stack bank.
- **Right:** USB, which the original does use for a plain `&b`.
- **Ours:** matched, as NOSTKDTB (setting it gives USB). Probe nf1 t9.

### 7. A pointer cast to `unsigned char` keeps its high byte when widened (every level)
- **Wrong:** in `unsigned long t = (unsigned char)&p[0];` (p a near
  pointer), the original loads the whole pointer word (`MOVW A, ...`) and
  zero-extends it with `ZEXTW`, so t gets all 16 bits of the address, not
  only its low byte. Seen in ext EI2OS.c.
- **Right:** load the byte (`MOV A, ...`, which clears AH), then `ZEXTW`:
  t is the address's low byte.
- **Ours:** matched (rule NOPTRBYTEW turns it off and gives the correct
  code). Gold only shows `&p[0]`, with p a parameter; the rule covers any near
  pointer cast to `unsigned char` and then widened to a long.

### 8. `++bf` / `--bf` on a bit field gives the unmasked value (every level)
- **Wrong:** the value of a prefix step on a bit field is the old field
  plus or minus one, before it is masked to the field's width. For example,
  with `struct { unsigned char ni : 7; } d;` holding 127, `g = ++d.ni;`
  stores 0 in the field but 128 in `g`.
- **Right:** the value should be the field's new value: 0.
- **Ours:** matched (rule NOBFPREVAL turns it off: the field is read back).
  Gold probe o0x/p2 bf (b5) at all six levels.

### 9. An unterminated character constant swallows the rest of the file
- **Wrong:** a `'` with no closing quote on its line (for example
  `#pragma intvect h12 H'0C`) makes the preprocessor read the rest of the
  file as part of the constant. It warns once, at the file's last line
  (`W1008P: unterminated character constant`), and everything after the
  quote is lost silently: in the probe, `main` vanished, and the link then
  failed with E4305L.
- **Right:** the constant should end at the end of its line, as other
  compilers do, so only that line is affected.
- **Ours:** matched in active text (rule NOCHAREOF turns it off; the W1008P
  warning itself is NOW1008P). Inside a skipped `#if` group we keep going at
  the next line, since what the original does there has not been probed.
  Vector probe hexnum.

### 10. At -O 4, `x - x` of floating-point values is folded to 0.0
- **Wrong:** at -O 4 and with -K SIZE or -K SPEED, the original reorders
  chains of float or double `+` and `-`. When that puts a variable (or a
  constant) against itself, it folds `x - x` to the constant 0.0. So
  `c - (c - a)` with c and a parameters is compiled as `a + 0.0`, and
  `(a + b) - a` as `b + 0.0`. For an infinite or NaN x the result should
  be NaN, but it is the other operand. The reordering itself also breaks
  exact two-sum and two-product code (Dekker's split), so the runtime
  library builds its math modules at -O 1.
- **Right:** floating-point `+` and `-` should not be reassociated, and
  `x - x` should be computed.
- **Ours:** matched (rule NOFRSELF0 turns the fold off; NOFREASSOC turns
  off the whole reordering). A variable set from a computed value (`c = 3.0
  * a;`) is not reordered against itself, as in the original. Gold probes
  b4/pv (g, k, q1, p4, p6) at -O 4.

### 11. A near pointer cast to a word integer, then widened, keeps the data bank (every level)
- **Wrong:** in `unsigned long t = (unsigned long)(unsigned int)p;` (p a
  near data pointer), the original drops the cast to `unsigned int` (both
  are one word) and widens the pointer as a pointer: `MOV A, DTB` and then
  the word, so the high word of t is DTB, not 0.
- **Right:** the `unsigned int` value converted to `unsigned long` keeps
  its value: the high word is 0 (`ZEXTW`).
- **Ours:** matched (rule NOPTRWDTB turns it off and gives the correct
  code). Without the word cast, `(unsigned long)p` giving DTB:offset is the
  original's chosen pointer-to-integer mapping, not a bug; we follow it
  (NONEARLONG). Gold probe pl (l1-l7) at -O 0 and -O 1.

### 12. `h++` on an `unsigned char` in a register does not wrap (-O 1 and up)

```c
int f(unsigned char a) { unsigned char h; h = a; if (g) h++; return h * 2; }
```

- **Original:** the local is kept in a word register and stepped with
  `INCW RW4`, with nothing to cut it back to a byte. With `h` at 255 the
  register becomes 256, so `h * 2` is 512.
- **Right:** 0. Clear the high byte after the step (`MOVW A, RW4; ZEXT`)
  wherever the whole word is read later.
- **Found:** volgen programs 79, 98 and 122, 2026-12-17. Gold probe wb1 a2-a4
  and a8 shows the original's code; ours is the same.
- **Also:** a post-decrement past zero, `while (n-- > 0) f(n); g(n);`, passes
  -1 to `g` where 255 is right (`DECW RW0` from 0), and `n & 0xFF` does not
  help: the mask on a byte is dropped. Gold probe pa29 ag29_m p1, 2026-12-31.
- **Also at -O 4 and -K SIZE/SPEED:** volgen 131069 (`h = a; ... else h++;
  return ... h * 2 ...` with `a` 255) prints 780 where 268 is right, in every
  model. Gold's own build of the program prints the same, 2027-01-02.

### 13. A constant `if` as a function's first statement loses the locals' debug symbols (-O 1 and up)
- **Wrong:** when the first statement of a function body is an `if` whose
  test is a constant (`if (N < 0) return -1;` with N a macro), whether the
  test folds true or false, the original writes no `._SYMBOL` line for any
  of the function's automatic locals. A debugger then cannot show them.
  Empty statements and empty blocks before the `if` (for example a debug
  macro that expands to `{};`) do not change this. A constant `if` later in
  the body does no harm, and -O 0 keeps the symbols.
- **Right:** each local's symbol as usual.
- **Ours:** matched (rule NOCIFSYM gives the symbols). Gold probe ds
  (e1, e3, e5 lose them; e2, e4, e6 keep them) at -O 1; ext tcp.c.

### 14. An unrolled down-counting `while` stops when the counter wraps (-O 3 and up)

```c
unsigned int x = 5;
while (x > 0) { x -= 2; g++; }
```

- **Wrong:** at -O 3 the original unrolls such a loop. It works out the
  trip count first, `(x + S - 1 - k) / S` for `while (x > k) x -= S;`, and
  runs that many trips. With an unsigned counter whose steps jump over the
  bound (`x` odd, step 2, bound 0), the C loop wraps past 0 to 65535 and
  never ends; the original runs it 3 times and stops. A signed counter near
  32767 overflows in `x + c` (undefined in C, so not a bug as such).
- **Right:** the loop as written (here, endless). Unroll only when the
  steps cannot pass the bound, or test the counter itself.
- **Ours:** matched (rule NOSUBUNR, -O 3 only; the original folds the
  steps differently from -O 4 up). Found by the -O 3 unrolling work,
  2026-12-31; probe pa9 ag9_o.

### 15. A byte element's compound assignment with a call reads the index twice (-K SIZE)

```c
unsigned char ba[8]; unsigned int uw;
void a6(void) { ba[uw] |= gf(); }   /* gf() may change uw */
```

- **Wrong:** at -K SIZE the original reads `ba[uw]` before the call, then
  reads `uw` again after it to make the address it stores to. If `gf()`
  changes `uw`, the value of one element, or-ed with `gf()`, is stored into
  another. At -O 1 the original keeps the index in RW0 across the call.
- **Right:** one address for the read and the store, as at -O 1.
- **Ours:** correct; we keep the index at -K SIZE too, so these functions
  differ from the original there. Found 2026-12-31 by the single-subscript
  compound operations work; probes pa19 ag19_a a6, ag19_b bbwo, bbws,
  ag19_c c5, c9.
- **Also at -O 4 and -K SPEED**, the value wanted too: `x = (ba[um] |=
  gf())` (um a global word, reached through its address register) reads
  `ba[um]` before the call and stores at `ba` plus `um` read again after
  it. Ours keeps the index at every level. Probe pa23 ag23_a.

### 16. A call through a static function pointer does not assemble (COMPACT, LARGE)

```c
static int (*fp)(int);
int k(int x) { return fp(x); }
```

- **Wrong:** in COMPACT and LARGE the original calls through the pointer
  with `CALL @ADB:LI_n`, a form the assembler rejects (E4535A), so the
  file does not build.
- **Right:** load the far pointer and call through it, as for a global
  function pointer.
- **Ours:** the same as the original (matched), so such a file does not
  build with ours either. Found 2026-12-31 by the nested-call work's
  runtime generator (its generator no longer uses function pointers).

### 17. A `while` entered without its test after a call that may change the value tested (-O 1 and up)

```c
extern unsigned char gf;
extern volatile unsigned int vr;
void fw(unsigned long);
unsigned char e1(void)
{
	gf = 0;
	fw(100);            /* may set gf */
	while (gf == 0) {
		if ((vr & 0x80) == 0x80) gf = 1;
	}
	return gf;
}
```

- **Wrong:** when the variable a `while` tests was set, earlier in the run
  of expression statements before the loop, to a value that passes the
  test, the original enters the body without testing, even when a call
  comes between the setting and the loop. That call may change the
  variable if it is a global, a static, or a local whose address has been
  passed out (`fp(&flag)`). The body then runs once when it should not run
  at all.
- **Right:** test first (jump to the test) unless nothing between can
  change the variable. For a plain local whose address is never taken, a
  call cannot change it, so entering the body is correct there.
- **Ours:** correct. We enter the body directly only for a plain local
  (rule NOWPCALLOK, which matches the original in that case), and test
  first for a global, a static or an address-taken local, so such
  functions differ from the original. Found 2027-01-02; probes pa117
  ag117_e e1 (global), e2 (address passed), e3 (static).

## C library

These are deviations recorded by the runtime-library work in asm/LIB-NOTES.md.
Our library follows the C standard here, not the original.

### 5. `atexit` overflows its table after 22 functions
- **Wrong:** the original always returns 0, but its table holds 22
  entries. From the 23rd call on, it overwrites whatever data follows. What
  gets overwritten differs by memory model.
- **Right:** hold at least 32 (the standard's minimum), and return
  non-zero when full.
- **Ours:** correct (32 entries). Probes ex1_22, ex1_23, ex1_24 show the
  difference.

### 6. `fgets(s, n, f)` writes one byte past the array
- **Wrong:** the original reads n characters and stores the NUL at
  `s[n]`, beyond the array.
- **Right:** read at most n-1 characters, so the NUL fits in `s[n-1]`.
- **Ours:** correct. Probes st4, st5.

## For the modified variant

A single option (for example `-K FIXBUGS`, which the original does not have)
could turn off every compiler entry above that we reproduce, so the default
stays byte-identical. Library entries are already correct in ours, so they
need nothing.
