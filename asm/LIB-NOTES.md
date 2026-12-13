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
| `%e`, `%f`, `%g`: the argument (8 bytes) is skipped and nothing printed until `double` is supported | — |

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
| `%e`, `%f`, `%g`: not yet (no `double`) | — |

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
| Where sections overlap, both toolchains give the later object's bytes; FLNK907S warns (W1308L, W1307L for two `INTVECT` sections), flnk907 does not | probes (`edges`, `reset8`, `twofiles`, `allvec`) |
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
only the linker's W1307L/W1308L warnings are missing on our side. Three
still differ, all in fcc907's handling of the pragma (not changed here):

- the third argument of `intvect` is ignored (`.DATA.L` is written);
- two functions for one vector: FCC907S stops with E4224C, fcc907 takes
  the last;
- a function that is not `__interrupt`: FCC907S warns W1338C and drops
  the vector, fcc907 writes it; and a vector number written `H'0C`:
  FCC907S warns (W1376C) and drops it, fcc907 accepts it (`0x0B` is
  accepted by both).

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
`sc1`, `sc2` (random and edge scanf cases) and `sj1` (setjmp). A program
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
level, `memmove` with `*--d = *--s`). `_doscan` is built at the normal
level in the small and medium models; in compact and large it stays at
`-O 0` (`FAR_OPTIONS`) until a wrong-bank bug is fixed. The 32-byte
scanset bit map stays: it is smaller anyway. `long3-crash.c` (`a * b +
a / b + (a % b)`) now compiles in every model, with the long helpers
called left to right as FCC907S does. Still open:

- New: in the compact and large models, at `-O 0`, `buf + (n & 3)` with
  `buf` a `static` array is written `MOVL A, #_buf` (the C name) instead
  of the static's label (`#LI_1`), so the link fails with E4314L (`buf +
  2` is right; medium and small are right; fcc907s compiles it). Found
  by the `strings` probe; `buf[i] = D[OFF[c] + i]` (qsr probe) does the
  same. No library source hits it; the probes are written in steps.
- Returning a local struct (`div`, `ldiv`) in compact and large copies
  through the wrong bank; the probes pass only because DTB equals the
  stack's bank there (maintainer's note).

Found while bringing up the compact and large models (each only with
far data; FCC907S compiles every case; cases kept with the
probes):

- **Wrong code, every `-O` level:** `*p->m++` (load or store, `p` a
  pointer to a struct, `m` a pointer member) neither reads `p->m` nor
  increments it: `*o->s++ = c` becomes `MOVW RW4, A / MOVW A, @RW3+8 /
  MOV @RW4, A` with A holding whatever was there, and `return *o->s++`
  becomes `MOV A, @A`. `sprintf` wrote nothing. The six uses in the
  library (`_doprnt`, `_doscan`, `fgetc` twice, `fputc`, `ungetc`) are
  written in steps (read the member, use it, store it back).
- **Wrong code, `-O 1` and above:** `_heap.c` (the heap) loops forever
  in the heap1 probe; at `-O 0` it is right. Not reduced to one
  function.
- **Wrong code, `-O 1` and above:** after an `if` that stores through
  `f`, `f->cptr = f->bptr` stores through a bank taken from a register
  never set (RW6) at the loaded value's offset (`@RW4+10`). `_fsetup`
  left a new stream's `cptr` NULL, so the first `fputc` wrote to the
  emulator's test port.

- **Wrong code, every level:** a far pointer difference (a long:
  `ptrdiff_t` is `long`) compared with an `int` is compared with `CMPL`
  straight from the `int`'s memory, reading the next word as well,
  instead of widening the `int` (FCC907S: `EXTW`). `fputc` did not
  flush a full buffer; it casts the difference to `int`.
- **Wrong code, every level:** `f->c = f->b + (n - w)` loads `f->b`
  into RL0, overwriting the RW0 that holds `f`'s address for the
  store, so the value goes to `f->b`'s offset + 10. `fflush` (after a
  short write) reads `f->bptr` into a local first.

- **Wrong code, every level:** `b->next = up->next == up ? b :
  up->next` sets RW0/ADB to `b` for the store, then reuses them to read
  `up->next`, so the store goes to `up->next`. The heap joined free
  blocks wrongly and corrupted memory (heap3 probe); `_hrelease`
  computes the value into a local first.

With two wrong-code bugs at `-O 1` and above, `mklib.py` builds the
compact and large libraries at `-O 0` until they are fixed (`-O` on its
command line still overrides; `FAR_OPTIONS` keeps `_heap` and `_doscan`
at `-O 0` then).
- **Crash, every level:** `p->size += (1 ? 4 : 2) + q->size;` (a
  constant conditional expression in a compound assignment through far
  pointers) stops fcc907 with "MOVL RL2, A overwrites a pending
  RW4/RW5"; with a plain 4 it compiles. `_heap.h` uses `#ifdef
  _FARDATA` (set by `mklib.py`) instead of `sizeof(char *) == 4 ? 4 :
  2`.
- **Crash, `-O 0`:** `*buf = fdata[fd][fpos[fd]];` (a two-dimensional
  static array indexed by another array's element) stops fcc907 with
  the same message. The library does not hit it; the probes' `ll.h` is
  written in steps.
- **Crash, every level:** `a[i] = (unsigned char)(rnd() % m);` (a
  static array element given the remainder of a call's result) stops
  fcc907 with "RW4/RW5 held across a call". Found by the qsort probe
  (qs1); the library does not hit it.
- **Crash, every level:** `f - tp->p` (the difference of struct
  pointers, the second a member read through a pointer in a global, as
  in `f - _ptr_file->StreamArea`) stops fcc907 with "MOVW RW4, A
  overwrites a pending RW4/RW5". Found by the st2 probe; the library
  does not hit it.
- **Link failure:** `buf + (n & 3)` with a static array (above).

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
| Compact (near code, far data) and large (far code, far data): `mklib.py -m compact` / `-m large` build `lib905c.lib`/`lib905l.lib`, their `if` libraries and `start907c.obj`/`start907l.obj`. The assembler sources are marked for far data too (`;@nd-begin`…`;@nd-end` near data only, `;@fd` far data only); rtl907's near `memcpy`/`memset`/`memcmp` are left out and the C versions used. `-D _FARDATA` tells the C sources (neither compiler names the model). Built at `-O 0` for now (compiler issues) | — |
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
