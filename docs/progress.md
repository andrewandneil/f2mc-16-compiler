# Progress: 1:1 output parity

How closely this compiler's output matches the original Softune FCC907S
V30L10. Each source file is compiled by both compilers with the same options,
and the `.asm` output is compared. A function counts as **exact** only when
every line of it is byte-identical, including debug directives (`._LINE`,
`._SYMBOL`, …) and label numbers. A file counts as **identical** only when the
whole file is byte-identical.

Snapshot taken on **31 December 2026**, at the commit this file was last changed in.

## Main corpus (target firmware, 35 files, 1659 functions)

These are the decompiled sources of the firmware the project targets. The
corpus is private and is not included in this repository.

Every function of every file is exact at every optimisation level and in
every memory model:

| Options | Files identical | Functions exact |
|---|---|---|
| default (`-O 0` equivalent), MEDIUM | 35/35 | 1659/1659 |
| `-O 0` | 35/35 | 1659/1659 |
| `-O 1` | 35/35 | 1659/1659 |
| `-O 3` | 35/35 | 1659/1659 |
| `-O 4` | 35/35 | 1659/1659 |
| `-K SIZE` | 35/35 | 1659/1659 |
| `-K SPEED` | 35/35 | 1659/1659 |
| `-model SMALL` | 35/35 | 1659/1659 |
| `-model COMPACT` | 35/35 | 1659/1659 |
| `-model LARGE` | 35/35 | 1659/1659 |

The corpus is also compiled with each of these options. Every file is
byte-identical and every function exact under every one: `-cpu` variants (16,
16F, 16H, 16L), `-K ADDSP`, `-K EOPT`, `-K FCONST`, `-K LIB`, `-K NOALIAS`,
`-K NOUNROLL`, `-K NOVOLATILE`, `-K SBIT`, `-K SCHAR`, `-J c`, `-INF line`,
`-INF src`, `-ramconst`, `-regbank`, `-ssb`, `-xauto`, `-ilm`, exception
handling, and no `-g`.

## Modified firmware (36 files, 1632 functions)

A privately modified version of the same firmware, used as a second test set.
Its remaining differences have been studied through small probe files, and
no rule was added that loses anything in the main corpus.

| Options | Files identical | Functions exact |
|---|---|---|
| `-O 0` | 36/36 | 1632/1632 |
| `-O 1` | 33/36 | 1626/1632 |
| `-O 3` | 33/36 | 1626/1632 |
| `-O 4` | 33/36 | 1626/1632 |
| `-K SIZE` | 33/36 | 1626/1632 |
| `-K SPEED` | 33/36 | 1626/1632 |

The functions still differing at `-O 1` and above come down to register and
stack-frame choices under register pressure, and to common `long`
values kept across a whole function. One of the six differs only in the next
function's debug record, which the count gives to the function before it.

## Second corpus (an earlier firmware version, 36 files, 1734 functions)

The decompiled sources of an earlier release of the same firmware, also
private. They were not used to develop the compiler: they were added on 28
December 2026, when this compiler matched 1731 of the 1734 functions as it
stood. The last three came from two small rules: how a bit-field test prints
its mask, and where a member array's offsets go when it is indexed.

| Options | Files identical | Functions exact |
|---|---|---|
| default (`-O 0` equivalent), MEDIUM | 36/36 | 1734/1734 |

## Third corpus (a related firmware, 66 files, 1875 functions)

The decompiled sources of a related firmware for another product, also
private. It was added on 30 December 2026, at 1860 of its 1875 functions;
the last fifteen came from volatile reads in compound assignments and call
arguments, compares and member-array forms at `-O 0`.

| Options | Files identical | Functions exact |
|---|---|---|
| default (`-O 0` equivalent), MEDIUM | 64/66 | 1875/1875 |

The two files that differ do so only in the order of their `._FILE` header
lines, which seems to come from a hash of the included files' names inside
the original. One of them depends on that run's temporary file name.

## Public repositories (6 repositories, 171 files)

F2MC-16 C code published on GitHub by others (see the Acknowledgements in the
README). It is compiled only, never run, and none of it is included here.

| Options | Files identical | Functions exact |
|---|---|---|
| `-O 0` | 160/171 | 846/846 (100%) |
| `-O 1` | 117/171 | 696/780 (89%) |
| `-O 3` | 107/171 | 660/780 (85%) |
| `-O 4` | 106/170 | 636/764 (83%) |
| `-K SIZE` | 113/171 | 680/780 (87%) |
| `-K SPEED` | 106/170 | 636/764 (83%) |

The file column ignores only the `._FILE` line, which holds the source's
path. Earlier snapshots counted files another way, so that column can't be
compared with them; the function column can.

Every file compiles at every level, so there are no compile failures. The
function totals differ between levels because the optimiser inlines and
removes functions. At `-O 4` and `-K SPEED` the original rejects one file: it
calls `strlen` with two arguments, which is an error once `strlen` becomes a
built-in. That file is left out at those two levels.

At `-O 0` every function is exact. At `-O 1` and above, the remaining
differences are mostly register choice and label numbering. A difference
early in a file often shifts the label numbers of every later function in it.

## Runtime library (98 files, COMPACT and LARGE models)

The C runtime library written for this project, compiled by both compilers.
The test set is a fixed copy of 98 of the library's source files, taken
before the floating-point functions were written. The counts are files
identical, out of 196 (98 files in each of the two far-data models):

| Options | Files identical |
|---|---|
| `-O 0` | 194/196 |
| `-O 1` | 136/196 |
| `-O 4` | 110/196 |
| `-K SIZE` | 130/196 |

At `-O 0`, only `_doscan` differs, in both models. Its code is correct, but
registers and order differ from the original's. Four other files (`_doprnt`,
`_strto`, `fflush` and `rand`) differed for a while after two new matching
rules fired outside the shapes their probes covered. Those rules are now
limited to their own shapes, and the library match is part of the gate.
At the optimised levels, the largest remaining class is which far-pointer
locals are kept in registers.

## Regression probes

There are 86 small probe files, each checked against the original's output
for one or more memory models. 85 are exact. The one that differs (`leaf4`) is
a known case kept as a marker.

## Whole programs

Matching the original says nothing about code it was never compared on, so
whole programs are also built with this project's tools alone (compiler,
assembler, linker, converter and runtime library), run in an emulator, and
their output compared with a gcc build of the same source. The programs are
mostly generated ones. Each is built in all four memory models at `-O 0`,
`-O 1`, `-O 3`, `-O 4`, `-K SIZE` and `-K SPEED`. All 6744 builds in the gate
are right, with the library built by the compiler under test. None of this
has been run on real hardware.

The compiler also checks each function's code against itself before writing
it out. If giving registers or loading data banks has changed what the code
does, the function is made again more simply: correct, but larger, and not
identical to the original's.

## Wrong-code checks

Every change is also checked for code that is wrong, not merely different.
These checks run on all of the output above, and each has a regression file
across every memory model and optimisation level. They cover register
clobbers, far-bank handling, narrowing to bytes, increments used as values,
and index registers changed in place. Bugs found in the original compiler
are listed in [ORIGINAL-BUGS.md](ORIGINAL-BUGS.md). By default we
reproduce them, for byte-identical output.
