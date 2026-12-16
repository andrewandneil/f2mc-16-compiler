# Notes: the C library, headers, library search and vector table

The provenance record for the runtime side: the C library in `lib/libc`
and `lib/libio`, the headers in `include/`, library archives in
`flnk907`/`flib907`, and the interrupt vector table. Every rule is listed
with its source:

- **std**: the C standard (C90).
- **doc**: Fujitsu's published documentation: the Softune C compiler
  manual (`FccE.hlp`), the linkage kit manual (`FLKITE.HLP`) and the
  MB90540/545 hardware manual. The help files were read as text with a
  WinHelp reader we wrote.
- **hdr**: the interface of Softune's headers (names, prototypes, types,
  macros, values, declaration order). The headers were read for this; none
  was copied.
- **probe**: running Softune's tools under Wine on inputs we wrote
  (compiler output, linker maps).
- **emu**: a test program linked once with Softune's library (as a black
  box) and once with ours, both run from reset in an F2MC-16LX emulator on
  the same inputs, and their outputs compared.

No Softune executable, DLL or library was disassembled, decompiled or
debugged, and no shipped source file (`start*.asm`, the headers,
`INCLUDE/SAMPLE`, `IOREG*.TXT`) was copied. The library's code was not
read: Softune's libraries were only linked into test programs and run.

## Headers (`include/`)

Our headers are written from the C standard and the interface programs
built with fcc907s expect. A program compiled against ours gives the same
assembly, debug records included, as against Softune's. That fixes more
than the prototypes:

| Rule | Source |
|---|---|
| With `-g`, every typedef and struct tag of the included headers is emitted (`._SYMBOL ... Y` / `._MEMBER`), in declaration order, with member names and offsets: the types must be declared in the same order with the same names | probe (fcc907s `-g` output) |
| The `.GLOBAL` lines for the external functions a program uses come in declaration order: prototypes must keep their order within a header | probe (two prototypes swapped: the `.GLOBAL` lines swap, in fcc907s and fcc907) |
| `._FILE` names every header opened, so the headers must include each other as Softune's do: `stdio.h` includes `stddef.h` then `stdarg.h`; `stdlib.h` and `string.h` include `stddef.h`; `math.h` includes `errno.h`; `unistd.h` includes `sys/types.h`; `_string.h` includes `stddef.h` | probe |
| fcc907s orders the `._FILE` lines by something that depends on each file's full path, so the order changes with the include directory; the test compares the set of names | probe (same program, two include directories) |
| Include guards (`__STDIO_H__` and the like), `_STDDEF_`, and the `#if !defined(EOF)`, `SEEK_SET`, `va_arg` and `EXIT_FAILURE` guards keep Softune's names, since a program may test them | hdr |
| `errno.h`: `EDOM` 29, `ERANGE` 33 | hdr |
| `fcntl.h`: `O_RDONLY` 0x001, `O_WRONLY` 0x002, `O_RDWR` 0x004, `O_APPEND` 0x008, `O_CREAT` 0x010, `O_TRUNC` 0x100, `O_BINARY` 0x8000; `open(char *, int, int)` | hdr, doc (FCC 8.5.1) |
| `stdio.h`: `FILE` is `struct _FILE { int no; char inf, pad; char *bptr; int bsize; char *cptr; int rs; }` (12 bytes); `fpos_t` is `long`; `_PTRFILE { int info1; int NumberofStream; FILE *StreamArea; }`; `stdin`/`stdout`/`stderr` are `_ptr_file->StreamArea` + 0, 1, 2; `BUFSIZ` 512; `_IONBF` 0, `_IOLBF` 1, `_IOFBF` 2; `EOF` -1; `putchar`, `putc`, `getchar`, `getc` are macros for `fputc`/`fgetc` | hdr |
| `stdlib.h`: `div_t { int quot, rem; }`, `ldiv_t { long quot, rem; }`; `RAND_MAX` 0x7fff; `EXIT_FAILURE` -1, `EXIT_SUCCESS` 0; no `getenv`, `system`, `strtod` aside | hdr |
| `stddef.h`: `ptrdiff_t` is `long`, `size_t` `unsigned int`, `NULL` `((void*)0)` | hdr |
| `setjmp.h`: `jmp_buf` is `int[10]`; `setjmp(env)` is the macro `_setjmp(env)` | hdr |
| `stdarg.h`: `va_list` is `char *`; each argument takes its size rounded up to even | hdr; doc (arguments are pushed as words) |
| `ctype.h`: the `is*` macros test `_ctable[(c)+1]` against class bits (upper 0x80, lower 0x40, digit 0x20, hex 0x10, control 0x08, space 0x04, punctuation 0x02, the space character 0x01); `tolower`/`toupper` are macros that evaluate their argument more than once | hdr |
| `limits.h`: `CHAR_MIN`/`CHAR_MAX` are those of `signed char` | hdr |
| `float.h`: `FLT_MAX` and the like are the objects `_FFLT_MAX`, `_FDBL_MAX`, ... | hdr |
| `unistd.h` declares `int lseek(int, off_t, int)` while the manual gives `long lseek(...)`; ours keeps the header's | hdr, doc (FCC 8.5.5) |
| `_string.h` declares `_memcmpFN` three times and `_memcmpNF` never, though the library has `__memcmpNF`; ours declares the same set (once each) | hdr; probe (STK list) |

Checked by `hdrcmp.py` (in the test scratch area, see "Tests" below): 19
programs, one per header plus two using all of them in two orders,
compiled by fcc907 against Softune's headers and ours at `-O 0`, `-O 1`,
`-O 4`, `-K SIZE`, `-model SMALL` and `-model LARGE` (114 compiles), and by
fcc907s at `-O 0` and `-O 4` (38): all identical once the include
directory is masked in `._FILE`.

## Library search (`flnk907`, `flib907`)

| Rule | Source |
|---|---|
| A library is searched only for symbols still undefined after the input objects are combined | doc (FLKIT 5.7) |
| Order: symbols named by `-el` from their library first, then the `-l` libraries in order, then the default libraries (named by `.LIBRARY` in the objects); repeated until no library adds a module | doc (FLKIT 5.7) and probe (p4: `-l two.lib,one.lib`, two's module comes first) |
| A module pulled from a library has its own references resolved in the same library first: the search goes on in one library until it adds nothing | doc (FLKIT 9.6) and probe (p4) |
| A library is searched in rounds: each round adds the modules defining the symbols then undefined | probe (p2, p4: a module's references come after the whole round) |
| Within a round FLNK907S's order is not alphabetical by symbol or module name (probe p3: `_e1` before `_b1`; p4: `_c3`, `_k5`, `_z9`); it looks like a hash table's. Ours takes symbols in name order, which matches p2 and p4 but not p3. Only the placement of library modules depends on it | probe |
| An `.IMPORT` that no field uses does not pull a module | probe (main imports `_a1` and `_c3`, uses only `_c3`: only `m_c` is linked) |
| `-L` directories are searched, then `LIB907` (`FETOOL`'s library directory is not used); names match without regard to case | doc (FLKIT 6.2.20, 6.2.21) |
| `-nl` turns off all library search and cancels earlier `-l`, `-L`, `-el`; `-nd` turns off the default libraries | doc (FLKIT 6.2.23) |
| A default library that cannot be found is an error in FLNK907S; ours ignores it, so existing links that name `lib905m.lib` but do not need it still work. An `-l` library that cannot be found is an error (F9012L) | doc (FLKIT A, F9012L); our choice |
| FLIB907S keeps modules sorted by name and refuses a module whose name or global symbols are already in the library; flib907 does the same | doc (FLKIT 10.2.1) and probe (`-m` list of p2's library) |

Our archive format is our own (see README.md): FLIB907S's `.lib` files
are not read.

## C library

Each function is written in C from the standard and compiled by fcc907
(`-O 4 -K SIZE`, code in `LIBCODE`), except where noted. Behaviour that
the standard leaves open follows the original, found by emulator runs.

| Function(s) | Rule | Source |
|---|---|---|
| memcpy, memset, memcmp | from `rtl907.asm` (hand-written, checked earlier) | NOTES.md |
| string functions | as the standard; `strcmp`, `strncmp`, `memcmp` return the difference of the first differing bytes as `unsigned char` | std; emu (1,600 random and edge cases) |
| memchr | the standard converts `c` to `unsigned char`; the original compares `c` with each byte as an `int`, so `memchr(s, -128, n)` and `memchr(s, 0x161, n)` find nothing. Ours follows the standard | std; emu (probe chr.c) |
| strchr, strrchr | `c` is converted to `char`, as the standard says | emu (probe chr.c) |
| rand, srand | x = x × 0x0A53E05D + 0x0030120B (mod 2³²), `rand()` is bits 16–30 of x; the initial seed is 1; `srand(s)` sets x = s | emu (sequences for seeds 1, 0, 2, 12345, 0xFFFF, 0x8000, solved for the constants, then checked) |
| `_string.h` variants | `_strcpyFN` copies from a `__far` string to a `__near` one: the second letter of the suffix is the first argument's kind | hdr |
| atoi, atol | as `strtol` but without `errno`; overflow wraps | emu (probe conv.c, seeds 1–6) |
| strtol, strtoul | leading white space as `isspace`; base 0 and 16 take a `0x`/`0X` prefix even when no hex digit follows, so `strtol("0x", &e, 0)` sets `e` to the start (no digits); an invalid base (1, below 0, above 36) converts nothing; `strtol` clamps to `LONG_MIN`/`LONG_MAX` and `strtoul` gives `ULONG_MAX` on overflow, both with `errno = ERANGE`; `strtoul` negates for a minus sign | std; emu (probe conv.c, 3,300 random and edge cases) |
| errno values | `EDOM` 29, `ERANGE` 33, as the header gives them | hdr |
| ctype table | `_ctype[257]`, index `c + 1`. Bits: upper 0x80, lower 0x40, digit 0x20, hex letter 0x10 (A–F, a–f only), control 0x08 (0x00–0x1F, 0x7F), space 0x04 (HT, LF, VT, FF, CR, space), punctuation 0x02, blank 0x01 (space only); 0x80–0xFF have no bits | hdr (macro bodies); emu (probe ctype.c: the table and all 13 functions for −1…255) |
| is…, tolower, toupper as functions | each calls its macro | std; emu (ctype.c) |
| malloc, free, calloc, realloc | see "Heap" below | |
| abs, labs, div, ldiv | as the standard; `div_t`/`ldiv_t` are `{quot, rem}`; quotients truncate towards zero; the most negative value wraps | std; emu (probe div.c, edge cases) |
| qsort | quicksort: the middle element is swapped to the front as the pivot; the right scan stops at the first element not greater than the pivot, the left scan at the first greater one; the left part is sorted before the right; a two-element range below the top takes one comparison. The order of equal elements therefore matches the original | emu (probes qs1, qs2 and qsr with seeds 1–3: 180 random arrays, sizes and comparison functions) |
| bsearch | halves a half-open range, `mid = lo + (hi - lo - 1) / 2`, and returns the first match it meets, so with repeated keys it finds the same element as the original | emu (qs probes) |
| atexit | up to 32 functions (the standard's minimum); a further call returns non-zero. **Deviation:** the original always returns 0 and its table holds 22: from the 23rd call it overwrites other data | std; emu (probes ex1_1, ex1_8, ex1_22) |
| exit | calls the `atexit` functions, last registered first, then `fclose`s each open stream (`no != -1`) in table order, then calls `_exit(status == 0 ? 0 : -1)` | std; emu (probes ex4 (return from `main`), exs, ex1_*) |
| abort | `fclose`s each open stream as `exit` does, then calls `_abort()`; `atexit` functions are not called | emu (probes ex2, ex7) |
| `_assert` (assert.h) | when the expression is 0, writes `"< Program Diagnosis *** information of fail expression >\n  file\t     : %s\n  line\t     : %d\n  expression : %s\n"` (file, line, expression text) to `stderr`, then calls `abort` | hdr (the macro's arguments); emu (probe ex3) |
| setjmp, longjmp | in assembly (`setjmp.asm`); `jmp_buf` (int[10]) holds RW0–RW3, RW6, RW7, the return address and the stack pointer; `longjmp(env, 0)` returns 1 | std; emu (probe sj1: jumps out of recursion, live registers, val 0 and negative) |
| stdio | see "Streams" below | |
| printf family | see "printf" below | |
| scanf family | see "scanf" below | |


### Heap

Each block starts with a word holding its data size; data is rounded up
to an even size, at least 2 bytes, so a block takes at least 4 bytes.
With far data (compact, large) the header is 4 bytes and data is a
multiple of 4, at least 4; a block is split only when a header and 8
data bytes (two units, as the 4 bytes of the near heap) would remain
(probes heap1 and heap2 in compact: same addresses as the original).
`malloc(0)` and `realloc(p, 0)` give NULL (the latter frees `p`).
Requests above 0xFFFC bytes, and `calloc` whose product overflows 16
bits, give NULL. The largest block on a fresh 16 KB heap is 16,382 bytes.
`realloc` always takes a new block, copies and frees the old one, even
when the size does not change.

Placement: the free list is circular and in address order. A search
starts after a rover and takes the first block big enough, splitting it
when at least 6 bytes (a size word and 4 data bytes) would remain, the
low part being allocated; the rover then rests at the block before the
one taken. When nothing fits, memory comes from the top of the heap and
the rover moves to the highest free block (not on failure). A freed block
next to free neighbours is joined to them; a free block that reaches the
top of the heap goes back to the unused memory.

Source: emu probes heap1–heap6 (fixed sequences: sizes, rounding,
splitting, reuse order, realloc moves, out of memory) all match the
original, except one case in heap6 (realloc shrinking a block while
several small holes exist); random sequences of malloc, free, realloc and
calloc (gen_heap.py) match for the first 16 to 79 operations, after which
the chosen addresses drift apart. **Known deviation:** where a block is
placed is not defined by the standard, and we have not found the
original's exact rule for all cases. Contents are kept correctly: 9,000
random operations with data checks, calloc zeroing and realloc copying,
gave no errors.

### Streams

`FILE` and the stream table are those of `stdio.h`: `_ptr_file` points at
a `_PTRFILE` of 20 streams (`_streams`); 0–2 are `stdin`, `stdout` and
`stderr`. A stream with `no == -1` is free. `inf` holds the buffering
mode (1 line, 2 full, 0 none), error 4, end of file 8, and two private
bits: pending output 0x10 and a buffer from `malloc` 0x20. `rs` counts
characters left in the input buffer; on an unbuffered stream `ungetc`
keeps its character in `rs` as 0xFF00 | c.

| Rule | Source |
|---|---|
| `_stream_init` opens streams 0–2 as files 0–2, line-buffered, each with a `BUFSIZ` buffer from `malloc`; the others get `no = -1`. Without it every stream has `no = 0` and is unbuffered | emu (probes st1, st2) |
| `fopen`: `r`, `w`, `a` give `O_RDONLY`, `O_WRONLY\|O_CREAT\|O_TRUNC`, `O_WRONLY\|O_APPEND\|O_CREAT`; a `+` or `b` in the next two places adds `O_RDWR` or `O_BINARY`, anything else ends the mode; any other first letter fails without calling `open`. It takes the first free stream (NULL if none, before `open`), calls `open(name, flags, 0777)`, then `isatty`: line buffering for a terminal, full otherwise; the buffer comes from `malloc` (unbuffered if that fails) | emu (st2) |
| `freopen` flushes and closes the old file, then opens as `fopen`; on failure the stream is freed | emu (st2) |
| `fflush` writes the pending output; a partial write keeps the rest and returns EOF without setting the error bit; a failed write (-1) sets it. On an input stream it seeks back over the unread characters (`lseek(no, -rs, SEEK_CUR)`) and empties the buffer. `fflush(NULL)` flushes every open stream | emu (st3, st4) |
| `fclose` of a free stream gives EOF; when the flush fails the file stays open | emu (st3) |
| `fputc` flushes when the buffer is full, and at `\n` on a line-buffered stream; unbuffered output is one `write` per character, but `fputs` and `fwrite` write an unbuffered string or element in one call | emu (st1, st4) |
| `fgetc` fills the buffer with one `read` of the buffer size; `read` returning 0 sets end of file, below 0 sets error. Reading after writing does not flush; the mode is not checked | emu (st4, st5) |
| `ungetc` fails at the start of the buffer, or when an unbuffered stream already holds a character | emu (st5) |
| `fseek` with an invalid `whence` gives -1 without calling `lseek`; it flushes, allows for unread input with `SEEK_CUR`, and empties the buffer and clears end of file even when `lseek` fails; `ftell` adds pending output and subtracts unread input | emu (st4) |
| `setvbuf` with an invalid mode, or a buffered mode with NULL and size 0, gives 1; it drops pending output without writing it | emu (st5) |
| `fgets(s, n, f)` reads at most n-1 characters. **Deviation:** the original reads n characters and stores the NUL at `s[n]`, beyond the array | std; emu (st4, st5) |
| `fread` and `fwrite` move bytes with `fgetc`/`fputc` (`fwrite` on an unbuffered stream: one `write` per element) and return the number of whole elements | emu (st4) |

### printf

`_doprnt` does the formatting for all six functions; the count is also
left in `_ptr_file->info1`.

| Rule | Source |
|---|---|
| Flags `- + space # 0`, width and precision as digits or `*` (a negative `*` width means `-`, a negative `*` precision means none), `h`, `l`, `L` | std; emu (pf1–pf9: 720 random sprintf cases; all match but one in pf3, where the generator passed 65535 as a `long` and `%s` then prints from address 0, whose bytes differ between the two builds) |
| `%p`: `0x` and four upper-case hex digits; `%lp`: a 32-bit (far) argument and eight digits; only the width applies | emu (pf_n, pf1–pf9) |
| `%%` takes a width; an unknown conversion is copied from its `%` | emu (pf1–pf9) |
| A zero printed with precision 0 gives no characters at all: no digit and no `+` or space sign (`%+.0d`, `% .0d`) | emu (pf1, pf2) |
| `%s` with a NULL pointer prints what is at address 0, as the original | emu (pf_n) |
| `%e`, `%E`, `%f`, `%g`, `%G` with the flags, width and precision above (precision 6 by default; `%g` strips trailing zeros unless `#`; the exponent has at least two digits) | std; emu (f1: 17 values × 17 formats; fp1–fp8: 640 random cases with flags, widths and precisions) |
| The digits: E = the binary exponent − 1023, first estimate e = (E × 1233) >> 12 (floor); x divided by (e > 0) or multiplied by (e < 0) the product of 1e1, 1e2, 1e4 … 1e256 for the bits of \|e\|, low bit first; then ×10 or ÷10 until 1 ≤ y < 10; the digits are y's exact expansion, rounded half up on the decimal digits | emu (fitted to f2: 103 values at `%.30e` and `%.17g`; f3: 1232 values from 1e-307 to 1e308 at `%.22e`; f5: binary exponents ±681 and ±877; all match) |
| `%g` chooses `e` or `f` style from the exponent before rounding, but counts the digits after the point from the exponent after it | emu (fp1–fp8) |
| Infinity prints `Inf` or `-Inf`, a NaN `NaN` (never with a minus sign); the `+`, space and `0` flags still apply (`0000000Inf`); -0.0 prints its sign | emu (f4) |
| A denormal with a non-zero top word prints as 0; one with a zero top word prints its raw fraction × 2⁻⁵⁶, exponent 0 | emu (f4) |

### scanf

`_doscan` does the scanning for `scanf`, `fscanf` and `sscanf`.

| Rule | Source |
|---|---|
| Conversions `d i o u x X p c s [ n %` with `*`, a width, `h` and `l`; integers are taken modulo 2³² and stored truncated; `%o`, `%u` and `%x` accept a sign; a scanset's `]` is literal first or after `^`, and `a-z` is a range unless the `-` is first or last | std; emu (sf1–sf9: 630 random sscanf cases, all matching) |
| Input ending before a conversion's first character gives EOF if nothing was assigned; so does a number that ends after its sign or after `0x` (`sscanf("+", "%d")`, `sscanf("0x", "%x")`); `0x` followed by a non-digit is a matching failure | emu (sc1, sf1–sf9) |
| `%%` at the end of input gives the count, not EOF | emu (sf1–sf9) |
| An unknown conversion ends the scan, as an input failure | emu (sf1–sf9) |
| `%Nc` from a string shorter than N stores nothing; from a stream it stores what it read | emu (sc1, sc2) |
| After the end of input no further `read` is made | emu (sc2) |
| `%e`, `%f`, `%g` (not `%E` or `%G`, which are unknown conversions): a sign, digits with at most one point, then `e` or `E`, a sign and digits; no length limit; converted by `strtod`; without `l` or `L` stored as `(float)d` | std; emu (ss0–ss4, ss4 with numbers up to 500 characters) |
| No digits, or none after the `e`, is a matching failure, or EOF if the input has ended; when the width stops the number, one more character is looked at for EOF | emu (ss0–ss3) |

### Floating point

The arithmetic is the floating-point helpers' (`rtlfp.asm`, from master),
which take a zero exponent for zero: a denormal argument counts as 0, and
a result below `DBL_MIN` is 0. `errno` values: `EDOM` 29, `ERANGE` 33.

| Rule | Source |
|---|---|
| `MEMCPYFF` (`rtl907.asm`), the block copy the compiler calls for doubles and structs when data are far: the count, the source's and the destination's far addresses on the stack (pushed in that order), `CALLP` in every model, the caller removes the arguments; it changes RW4 and RW5 only | doc (the compiler's call sites, FLOAT-NOTES.md, "Far data"); emu (cp: double and struct copies in compact; f1–f5, fp1–fp8 in compact and large) |
| `float.h`'s objects `_FFLT_MIN/MAX/EPS`, `_FDBL_MIN/MAX/EPS` and `_huge_val` (`HUGE_VAL`, +inf) have the original's values | hdr; emu (fl) |
| `strtod`: up to 19 significant digits (leading zeros skipped, the rest truncated) make a 64-bit integer, converted to double with one rounding, then multiplied by 1e±(2^i) for each bit of the exponent, low bit first | emu (fitted; sd0–sd8: random and edge cases, all match) |
| `strtod`: overflow gives +HUGE_VAL with `ERANGE`, also for negative input; a zero result is +0 with `ERANGE`, also for negative input; a denormal result is kept without an error | emu (sd8, sd9) |
| `strtod`: an exponent beyond ±511 makes the original read past its table of powers; ours gives the standard result there (+inf or 0, `ERANGE`). The only intended difference: 5 cases of sd9 (`1e-512`, `1e32768`, `1e-99999`, `1e4294967296`, `1e-4294967297`) | std; emu (sd9) |
| `atof(s)` is `strtod(s, NULL)`, `errno` included | std; emu (sd0–sd9) |
| `fabs`, `floor`, `ceil`, `modf`, `frexp`, `ldexp`, `fmod`: bit-exact. `floor` and `ceil` never give -0 (`ceil(-0.5)` is +0) and give 0 for a denormal; `modf` of an infinity or NaN returns it with integer part +0, of a denormal returns it, and a zero fraction is +0; `frexp` of an infinity or NaN is a domain error (the NaN as below, `*exp` untouched), of a denormal returns it with exponent 0; `ldexp` returns a denormal, an infinity or a NaN unchanged, adds the exponents as 16-bit `int`s (so `ldexp(1.0, 32767)` is 0) and gives ±HUGE_VAL or ±0 with `ERANGE` out of range | emu (m_fabs … m_fmod: all match) |
| `fmod(x, y)` = (x/y − trunc(x/y)) × y; x itself when \|x/y\| < 1 (x/y 0 included); +0 when x/y is 2⁵² or more or overflows; x for an infinite or NaN y or a zero or denormal x; y zero or denormal, or x infinite or NaN: domain error | emu (fitted; m_fmod all match) |
| Domain-error NaNs are made from the argument: `asin`, `acos`, `frexp`, `tan`, `log(-inf)`: x with 7FF8H ORed into its top word; `log`, `log10`, `sqrt` of a negative x, `fmod`: 7FF8H over x's low 48 bits; `sin`, `cos`, `pow`: 7FF8000000000000H; `atan2`: the same with x's sign | emu (m_*) |
| `pow`'s NaNs differ: for `pow(0, 0)` the original returns 7FF8H over stack contents (A5A5…), for a negative x with a non-integer y bits of an intermediate result; ours returns 7FF8000000000000H | emu (m_pow) |
| `exp`: overflow (+HUGE_VAL, `ERANGE`) from x = 709.782712893384, the double nearest log DBL_MAX, though e^x is still finite there; a result below DBL_MIN is 0 with `ERANGE`; ±inf and NaN give inf, 0 and the NaN without an error | emu (m_exp, thr) |
| `cosh`, `sinh` overflow exactly where `exp` does (\|x\| ≥ 709.782712893384), `ERANGE`; `tanh` of a NaN is 1, of -0 is +0 | emu (m_cosh, m_sinh, m_tanh, thr) |
| `log`, `log10`: 0 or a denormal gives -HUGE_VAL with `ERANGE`; a negative x (−inf included) is a domain error; +inf and NaN are returned | emu (m_log, m_log10) |
| `sqrt`: a negative x (−inf included) is a domain error; ±0 and a denormal give a zero with their sign; +inf and NaN are returned. Ours is correctly rounded; the original's is up to 3 ulps off | emu (m_sqrt) |
| `sin`, `cos`, `tan`: 0 (no error) from \|x\| = 2⁵² on; infinity or NaN is a domain error; `tan(-0)` is +0 | emu (m_sin, m_cos, m_tan, thr) |
| `atan` of a NaN is π/2 with its sign; `atan2` counts a NaN as +inf, gives ±π/2 for a zero or denormal x, and a domain error for two zeros or two infinities | emu (m_atan, m_atan2) |
| `pow`: a NaN counts as an infinity of its sign; x⁰ is 1 except for x zero, denormal, infinite or NaN (domain error); 1ʸ is 1 for every y; 0ʸ is x's zero for y > 0 and a domain error for y < 0; a negative x needs a finite integer y; ±inf and \|x\| ≠ 1 give inf or 0 without an error; otherwise e^(y log x), overflowing and underflowing as `exp` (so `pow(DBL_MAX, 1)` is +inf with `ERANGE`) | emu (m_pow) |
| The original gives wrong values for the smallest normal, 2.2250738585072014e-308: `tan` −1353.2, `exp` −7.7e-127, `cosh` −6.5e125. Ours gives x, 1 and 1 | emu (m_tan, m_exp, m_cosh) |

The other functions are written from the definitions (not copied): argument
reduction, then Taylor series, with the parts that need more than a double's
precision carried as hi + lo (Knuth's exact sum, Dekker's exact product):
`exp` reduces by n ln 2 (Cody and Waite), `log` by the nearest sixteenth and
2 atanh, `sin`/`cos`/`tan` by n π/2 with π/2 in four doubles, `atan` by the
nearest quarter, `asin`/`acos` through atan and sqrt(1 − x²). Over the
m_* probes (150 to 429 cases each) every result is within 1 ulp of the
correctly rounded value, as the original's are, and in most of the cases
where the two differ ours is the correctly rounded one. These modules are
built at `-O 1` (see "Compiler issues found").

## Low-level I/O (`lib905mif.lib`)

The standard library calls `open`, `close`, `read`, `write`, `lseek`,
`isatty`, `sbrk`, `_exit` and `_abort`, which the program supplies for its
hardware (doc: FCC 7.2, 8.3, 8.5). Each is a separate library member, so
a program that defines one of them replaces just that one. Our
`lib905mif.lib` reimplements the simulator version the manual describes
(FCC 10), which our emulator tests use:

| Rule | Source |
|---|---|
| An I/O section `IOPORT` (absolute, at 0, 5 bytes): file n reads and writes the byte at IOPORT + n; files 0, 1 and 2 start open; `open` takes the first unused one, ignoring the name and mode; five files at most | doc (FCC 10.5) and probe (FLNK907S map: `IOPORT IO ABS 0000-0004`) |
| `read` of file 0 is a line read: it stops after `\n` and echoes each character to file 1; other files read the full count | doc (FCC 10.5) |
| `lseek` always fails (-1) | doc (FCC 10.5) |
| `sbrk` hands out a fixed 16 KB area (`HEAP_SIZE`); `(char *)-1` when a request does not fit | doc (FCC 8.5.7, 10.6) and probe (DATA grows by 16 KB when malloc is linked) |
| `_stream_init()` sets up the stream table; the startup routine calls it before `main` | doc (FCC 8.2) |
| The original V30L10 `lib905mif.lib` has no `_exit` or `_abort` (its `.stk` list names them, but linking a program that calls `exit` fails with E4305L), so test programs supply their own; ours does the same | probe (ex5, ex6: FLNK907S) |

## MCU registers (`include/mb90540.h`)

`asm/lib/io/mkio.py` holds the register table and writes the header and
`asm/lib/io/mb90540.asm`, which defines each register object in its own
absolute section (built to `target/lib/mb90540.obj`; link it with the
program). Nothing is taken from Softune's sample headers or I/O files.

| Rule | Source |
|---|---|
| 266 registers: every one in the I/O map (table A-1) and the CAN controllers' registers and message buffers (table 21.3-1, chapter 21), at their addresses | manual (CM44-10108) |
| Bit names as in each register's bit-configuration figure; reserved and unused bits are unnamed; `A/D` is `AD`, `TS2.2` `TS2_2`, `AMS3.1` `AMS3_1`. OCS2/OCS3 and ICS23–ICS67, documented only for channels 0/1, take the same names with their own channel numbers; ICR bits are named as written (ICS3–ICS0), with `ICRnn_S0`/`_S1` for the read view | manual (figures per chapter) |
| `IO_<reg>` is a union of the byte or word (or byte array) and `bit`, one-bit fields from bit 0 up: both compilers allocate bit fields from the least significant bit, for `unsigned char` and `unsigned short` | probe (bf.c: SETB/CLRB bit numbers, identical code) |
| Registers at 0000H–00FFH are `__io`; those above (PADR, PPG reload, capture/compare data, CAN at 3A00H–3DFFH) are plain `volatile` objects (near with near data; with far data reached through ADB with their bank, as for any variable), because I/O direct addressing reaches only 0000H–00FFH | manual (B.3, "I/O direct addressing") |
| A program using every register macro and one bit in seven compiles to identical assembly with fcc907 and FCC907S, with and without `-g` (8,855 `._SYMBOL`/`._TYPED` lines; only the `._FILE` paths differ); linked with either toolchain, all 266 symbols are at the table's addresses | probe (ioreg/use.c, both maps) |
| The same holds in all four models: identical assembly in small, medium, compact and large, with and without `-g`; in compact and large the program linked with each toolchain gives the same bytes | probe (ioreg/use.c, `-model` each; c/, l/ links) |

## Interrupt vector table

The table is at FFFC00H–FFFFFFH, four bytes a vector, vector n at
FFFFFCH − 4n; vector 8 (FFFFDCH) is the reset vector, whose fourth byte
is the mode data.

| Rule | Source |
|---|---|
| The original writes only the vectors a program names with `#pragma intvect f n`: one `INTVECT` section (absolute, from the lowest vector named) with `.ORG` gaps; unnamed vectors are not in the output at all (left erased). Neither the compiler, the library (`lib905m.lib` adds no vector section) nor Softune's own prebuilt startup object (`start905m.obj`, linked as a black box: it writes no vector, not even the reset vector) fills them | probes (`none`, `one`; startup object linked with programs `v1`, `v3`) |
| Only `#pragma defvect f` fills the rest: FCC907S then writes all 256 vectors, f in every one not named, vector 8 included. Linked with a startup file that sets the reset vector, FLNK907S warns W1308L (overlap) and the later section wins in the output, so the reset vector becomes f | probe (`v2`) |
| Where sections overlap, both toolchains give the later object's bytes and warn (W1308L, W1307L for two `INTVECT` sections; flnk907 since master ae0f834) | probes (`edges`, `reset8`, `twofiles`, `allvec`) |
| `#pragma intvect f n m`: the original writes `.DATA.E _f` and `.DATA.B m` (m is the vector's fourth byte) | probe (`bank`) |

Probe links (both toolchains, our `start907.asm`, bytes at FFFC00H–FFFFFFH
compared): `none`, `one`, `edges` (vectors 0, 7, 9, 255), `reset8`,
`twofiles`, `extern` (handler in another file), `allvec` (255 vectors),
`beforedef` (pragma before the function) give the same bytes, and so,
since fcc907 has `#pragma defvect` (master 4f3d8af), do `defvect`
(defvect with one intvect), `defvect0` (defvect with no intvect:
neither compiler writes a table, so only start907's reset vector is
set), `defvectx` (the default handler in another file) and
`defvect2` (defvect before intvect, a second file with its own intvect);
and since master ae0f834 (2026-12-14) so do `dup` (two functions for
one vector: both compilers stop with E4224C), `plainfn` (a function
that is not `__interrupt`: W1338C and the vector dropped) and `bank`
(`intvect`'s third argument: `.DATA.E _f` / `.DATA.B m`), with the
same compiler and linker messages (W1307L/W1308L included), and since
2e78d1e `hexnum` (`H'0C`: W1376C, and the open `'` swallows the rest of
the file, `main` included, in both compilers; both linkers then report
`start907.asm(101) E4305L` for `_main`, once for each reference as
FLNK907S does). All 16 match.

Our `start907.asm` sets the reset vector itself (RESVECT), which
Softune's startup does not. A program therefore gets the vectors it
names plus the reset vector, and the other vectors are left erased, as
with the original toolchain. There is deliberately no default table in
the startup: a program that wants every vector filled uses `#pragma
defvect` (decided with the compiler's maintainer). With defvect the
reset vector is the default handler too, as in the original, unless
the program names vector 8 or the startup's RESVECT is linked after it.

## Tests

The tests live outside the repository (they use Softune's tools as the
oracle): an F2MC-16LX emulator (`f2run`, built on the CPU core of the
project's radio simulator) runs both images from reset with RAM filled
with A5H and reports what the program writes to a test port and to the
IOPORT files, the halt state, and for chosen functions each call's stack
depth and changed registers; `rt.py` builds a test driver with both
toolchains and compares. Placement used for the tests: code at FF8000H,
data from 0200H, stack at 7000H, constants at 8000H in bank 0 (the
emulator has flat memory, so the ROM mirror is not needed).

Test programs so far: `strings` (random string-function cases), `chr`,
`rand`, `conv` (random and edge conversions), `ctype`, `heap1`–`heap6`
(fixed heap sequences), `gen_heap.py` (random heap sequences), `div`,
`qs1`, `qs2`, `qsr` (sorting and searching), `ex*` (exit, atexit, abort,
assert), `st1`–`st5` (streams, over a logging set of low-level I/O
functions with in-memory files), `pf*` (random sprintf cases), `sf*`,
`sc1`, `sc2` (random and edge scanf cases), `sj1` (setjmp), and for
floating point `f1`–`f5`, `fp1`–`fp8` (printf), `ss0`–`ss4` (scanf),
`sd0`–`sd9` (strtod, atof), `fl` (float.h's constants) and `m_<function>`
with `thr` (math.h, from `gen_math.py`). A program
that uses nothing from the library must still have a `LIBCODE` and a
`CONST` section for FLNK907S's `-sc` list, or the original link fails
(E4302L). The
heap tests print addresses relative to the first block, because the heap
area itself is placed differently in the two links.

## Compiler issues found

Each was reported to the compiler's maintainer with a reduced case.
Fixed on master by 0b3de3d (the library no longer works around them):

- `*--d = *--s;` with pointer parameters stopped fcc907 ("MOVW RW0, A
  overwrites a held register").
- At `-O 1` and above fcc907 could write `MOVL VL1, A`, an internal
  register never given a place (a quicksort calling through a function
  pointer); `qsort.c` was built at `-O 0`.
- `-(unsigned long)x` was computed as `x - 0`; the library wrote
  `0UL - x`.
- A frame of 255 bytes or more was set up with `LINK #n`, whose operand
  is 8 bits, so the locals overlapped the stack (fcc907s writes `LINK
  #0` / `ADDSP #-n`). `_doscan` keeps its scanset as a 32-byte bit map.
- At `-O 4` a large function could get a short branch out of range
  (E4541A); `_doscan.c` was built at `-O 0`.
- With far data, `f->cptr - f->bptr` was written as `MOVL A, @RL3+4`,
  an addressing form the CPU does not have (E4535A); five library
  sources could not be built for compact and large.

State after merging master (to 0b3de3d, 2026-12-13): the negation, the
large frame, the out-of-range branch, `VL1`, the far pointer difference
and `*--d = *--s` are fixed, and the library's workarounds for them are
gone (`-x` again in `_doprnt` and `fflush`, `qsort` built at the normal
level, `memmove` with `*--d = *--s`). The 32-byte scanset bit map
stays: it is smaller anyway. `long3-crash.c` (`a * b + a / b + (a %
b)`) now compiles in every model, with the long helpers called left to
right as FCC907S does.

Found while bringing up the compact and large models (each only with
far data; FCC907S compiles every case; cases kept with the probes).
State after merging master (to 4c845f8, 2026-12-14), each case checked
at `-O 0`, `-O 1` and `-O 4` in both models:

- **Fixed, and the library is written plainly again:**
  - `*p->m++` (`p` a pointer to a struct, `m` a pointer member) read
    and incremented nothing (`sprintf` wrote nothing). Its six uses
    (`_doprnt`, `_doscan`, `fgetc` twice, `fputc`, `ungetc`) are
    back to `*p->m++`.
  - A far pointer difference compared with an `int` was compared with
    `CMPL` straight from the `int`'s memory (FCC907S widens it with
    `EXTW`); `fputc` no longer casts the difference to `int`.
  - `f->c = f->b + (n - w)` overwrote the register holding `f`'s
    address with `f->b`; `fflush` no longer reads `f->bptr` into a
    local first.
  - `b->next = up->next == up ? b : up->next` stored through
    `up->next`; `_hrelease` no longer computes it into a local first.
  - `_doscan` read through the wrong bank at `-O 1` and above; it is
    no longer kept at `-O 0`.
  - `buf + (n & 3)`, with `buf` a `static` array, was written `MOVL A,
    #_buf` (the C name) instead of the static's label, so the link
    failed (E4314L).
  - Crashes ("MOVL RL2, A overwrites a pending RW4/RW5", "RW4/RW5 held
    across a call"): `p->size += (1 ? 4 : 2) + q->size`; `*buf =
    fdata[fd][fpos[fd]]` at `-O 0`; `a[i] = (unsigned char)(rnd() %
    m)`. `_heap.h` still uses `#ifdef _FARDATA` rather than `sizeof`.
  - Returning a local struct (`div`, `ldiv`) now copies from the stack
    bank (`USB`).
- **Fixed on master by 5187785 (2026-12-14):**
  - Wrong code, `-O 1` and above: a store of a pointer (or long) member
    through a pointer held in a register took its bank and offset from
    the wrong registers. `p->b = get(512)` with `p` in RL0 stored
    through `ADB:@RW4+2`, RW4 being the call's own result, with the
    bank from RW6, never set (`far-member-call-store.c`); after an `if`
    that stores through `f`, `f->cptr = f->bptr` did the same
    (`far-member-copy-after-if.c`). Building the library at `-O 4`
    showed it in `_strinit` (stdin, stdout and stderr got no buffer),
    `_fsetup`, `fgetc`, `fflush`, `fseek` and `_heap`, found by building
    each module alone at `-O 4` with the rest at `-O 0` (the st2, st3,
    sc1 and heap probes).
  - Wrong code, `-O 0` (new in 4c845f8): `h[i] = get("m", "w")` held
    the call's result in RL2 while `MOV R0, #2 / LSLL A, R0` scaled the
    index, and R0 is RW4's low byte (`far-call-index-store.c`; the st3
    probe's loop opening files until `fopen` fails never stopped).
- **Fixed on master by ae0f834 (2026-12-14):**
  - Wrong code, `-O 1` and above: a pointer member copied to another
    (`nb->next = p->next`, `prevp->next = p->next` in `_halloc`) stored
    `nb` itself (`far-member-copy-rl3.c`; the heap1, heap2, heap3 and
    heap6 probes). `_heap` is no longer kept at `-O 0`.
  - Crash, `-O 1` and above: `f - tp->p` (`far-ptrdiff-member.c`).
  - The large model, `-O 0`: a branch out of range (E4541A) in the qs1
    probe (`large-bra-range/`).

Since ae0f834 `mklib.py` builds every model, compact and large
included, at `-O 4 -K SIZE`. No compiler issue found by the
library or its probes is open.

Found while writing the floating-point functions (cases in the probes'
`bugs/` directory):
- **Fixed on master by 63ebab7 (2026-12-14):**
  - `p->e = (int)(b >= 0 ? b >> 1 : -(b >> 1))` with a long `b` stopped
    fcc907 in the small and medium models ("MOVL RL0/RL3 overwrites a
    held register"; `member-cond-shift-crash.c`). Its fix left compact
    and large holding the negated long in RL1, over the frame pointer
    RW3, at every level; fixed on master by 8807d9f (2026-12-15). No
    library module was affected: compiled C in the library uses no RL1
    in any model.
  - A file-scope initializer referring to itself made fcc907 panic
    (`filescope-neg-assign-panic.c`).
- **Fixed on master by e2c8ca0 (2026-12-14):**
  - Wrong code, `-O 1` and above: `x = -x` on a double parameter copied
    7 bytes from an unset register (small, medium; compact and large
    stopped at `-O 4`); `printf("%f", -1.5)` printed `-0.000031`
    (`double-negate-param-copy.c`). The `-O 3` loop-guard part of it
    tested the old `x` after `x = -x; while (x >= 10.0)`.
  - Wrong code, `-O 1` and above: after `u.d = x;`, a store into `u.w[3]`
    went to `x` (`union-copy-store-to-source.c`; `printf("%f", -1.5)`
    looped for ever).
  The library worked round these with `x *= -1.0` and a local; both are
  gone.
- **Fixed on master by cf113bd (2026-12-14):** at `-O 4` fcc907
  reassociated double additions: `c - (c - a)` was computed as
  `(c + -c) + a`, also with `c` a local set from an expression, where
  FCC907S `-O 4` keeps the operations as written
  (`double-reassoc-local-O4.c`; `sin(1e9)` was wrong from the 8th digit).
  FCC907S `-O 4` itself folds
  `c - (c - a)` and `(a + b) - a` when the operands are parameters, so
  exact-arithmetic code (two-sum, Dekker's split) cannot be built at
  `-O 4` by either compiler: `mklib.py` builds math.h's modules at
  `-O 1` (`OPTIONS`).
- **Fixed on master by 5629b6d (2026-12-14):** compact and large, `-O 1`
  and above: a forward branch past a return path was a short `BRA` out of
  range (E4541A), where FCC907S writes `BRA16`; instructions with an
  `SPB:` prefix were sized too short (`far-bra-range-O1.c`; `modf`, `exp`
  and `pow`).
- **Fixed on master by 3872f43 (2026-12-14):** compact and large, `-O 1`
  and above: in `f(&o, va_arg(ap, double), ...)` fcc907 held `&o` in RL2
  across the `MEMCPYFF` that copies the double, which changes RW4 and
  RW5; FCC907S holds it in RL3 (`far-arg-rl2-memcpyff.c`;
  `sprintf("%f")` wrote through a null pointer).
- **Fixed on master by 450c168 (b41d316, 2026-12-15):** compact and
  large, `-O 3` and above, a regression of 2026-12-14: the register
  allocator moved a far pointer's register pair without its halves, so a
  store went through another pair (`far-cond-store-rl3.c`): `strtod`'s
  `*endptr = s` wrote over the string, and `free` merging two blocks
  wrote to I/O addresses 2–4.
- **Fixed on master by addbdf0 (2026-12-15):** `-O 1` and above, in
  medium, compact and large: the divisor of a long division loaded into
  RL3, where `DIVL` takes it in RL2 (`divl-divisor-rl3.c`).
- **Fixed on master by 22671c1 (2026-12-15):** compact and large, `-O 1`
  and above: a `MODL` result kept in RW0 was overwritten when the far address of an
  array element is built in RL0 (`far-modl-rw0-rl0.c`): `_doscan`'s float
  conversion wrote a wrong exponent digit (`sscanf("1.5", "%lf")` gave
  15).

Neither compiler predefines a macro for the memory model (FCC907S was
probed with 18 likely names; only `__CPU_MB90F549G__` is defined, by
both), so the library's sources learn of far data from `-D _FARDATA`,
which `mklib.py` passes.

## Memory models

| Rule | Source |
|---|---|
| Medium (far code, near data): `lib905m.lib`, `lib905mif.lib`, `start907.obj` | — |
| Small (near code, near data): `mklib.py -m small` builds `lib905s.lib`, `lib905sif.lib` and `start907s.obj` from the same sources. The C files are compiled with `-model SMALL`; the assembler files are written for the medium model and `mklib.py` derives the small version: lines ending `;@far` go, lines starting `;@near` are used, and after a `;@near-calls` line `RETP` becomes `RET`, `CALLP _f` `CALL _f`, and stack arguments move down by 2 (`@RW3+6` is `@RW3+4`) | — |
| In every model both compilers call the arithmetic helpers (`MULL`, `DIVL`, `DIVW`…) with `CALLP`, so they stay far; C functions, `memcpy` included, are called near in the small model, with the first argument at `@RW3+4` | probe (sm/t.c, FCC907S `-model SMALL`) |
| In the small model `setjmp` keeps no PCB (offset 14 is unused) and `longjmp` returns with `RET` | std; emu (sj1 in the small model) |
| Softune's small library places its code in `CODE`, not `LIBCODE` | probe (FLNK907S map) |
| Every probe gives the same result in the small model as in the medium model (71 programs: the ones that match Softune in medium match in small, the known deviations stay the same), except ex1_23 and ex1_24, which match only in the small model because what Softune's overflowing `atexit` table overwrites differs | emu (all probes, both models) |
| Compact (near code, far data) and large (far code, far data): `mklib.py -m compact` / `-m large` build `lib905c.lib`/`lib905l.lib`, their `if` libraries and `start907c.obj`/`start907l.obj`. The assembler sources are marked for far data too (`;@nd-begin`…`;@nd-end` near data only, `;@fd` far data only); rtl907's near `memcpy`/`memset`/`memcmp` are left out and the C versions used. `-D _FARDATA` tells the C sources (neither compiler names the model). Built at `-O 4 -K SIZE`, as medium and small | — |
| Far data: each module's variables are in `DATA_<mod>`/`INIT_<mod>` with values in `DCONST_<mod>`, constants in `CONST_<mod>`, listed in the DCLEAR and DTRANS tables the start file walks; in compact the library's code is in `CODE`, in large in `CODE_<mod>` | probe (FCC907S -S, both models) |
| `setjmp` with far data takes a far `jmp_buf` (the same layout), reached through RL2 | std; emu (sj1 in compact and large) |
| `%p` with far data prints the far pointer, 8 digits (`0x00000408`), as `%lp` does | emu (pf1, compact) |
| Softune's far-data `printf` loops for ever on `"%+0.0y % 012hd %0*.0s|"` (an unknown conversion with flags); ours gives what Softune's medium library gives. Not copied | emu (pf2, compact and large) |
| Every probe gives the same result in compact and large as in medium, apart from: printf output that prints a buffer's address (the data layout differs: 0x408 against 0x414); pf3 in large (its case 13 passes 65535, a long, where `%d` and `%s` follow, so `%s` reads a wild pointer: undefined, both libraries fail); heap6 matches there though it differs in medium (the far heap's coarser rounding hides that case of the placement deviation); ex1_23/24/28 depend on what the overflowing `atexit` table overwrites | emu (all probes, four models) |

## Assembler differences

- FASM907S warns (W1527A) about a symbol that is used but neither defined
  nor declared, and makes it external; fasm907 makes it external without
  the warning.
- In `.SECTION ..., LOCATE=H'0020'` (a closing quote after an `H'`
  number), FASM907S warns W1511A/W1535A and uses the value; fasm907
  reports an unterminated character constant and drops the line, so the
  section is not opened. The register file uses `0x` numbers.
