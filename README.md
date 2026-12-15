# f2mc-16-compiler

A reimplementation, written in **Rust**, of the Fujitsu Softune C compiler for
the F2MC-16 family (`fcc907s`), version **V30L10**:

```
F2MC-16 Family SOFTUNE C Compiler V30L10.
```

The goal is **as close to 1:1 parity with the original as possible**. Given the
same C source and the same options, it should produce the same `.asm` byte for
byte. That includes debug directives (`._LINE`, `._SYMBOL`, `._BTYPE`, …),
label numbering, register allocation and the optimiser's choices. The
reference is the original V30L10 `FCC907S.EXE` running under Wine. Rules are
worked out by comparing our output with the original's.

## How it was made

The compiler was built mainly by black-box reverse engineering. Small C
programs were compiled with the original compiler, and the rules were inferred
from its assembly output. The code generator's rules come from these input
and output comparisons.

V30L10 is the reference because it is the version the target firmware was
built with. The firmware's decompiled sources were compiled with each
installed release, and only V30L10 reproduced the original binary.

One exception to the black-box approach: at the start, the printable strings
in the driver (`FCC907S.EXE`) were listed with `strings`. These were option
names and messages. The driver's plain-text option and usage files were also
read.

This is not a formal clean-room implementation. The same developers (with
AI assistance) observed the original and wrote the reimplementation. There
were no separate specification and implementation teams, and no reviewed
specification. Probing the original needs a licensed Softune installation;
check its licence terms before doing the same.

This project is not affiliated with or endorsed by Fujitsu. It includes no
Fujitsu binaries, libraries or headers. The tools in `tools/` expect your own
Softune install.

## Building

```sh
cargo build --release
./target/release/fcc907 -cpu MB90F549G -model MEDIUM -g -S foo.c -o foo.asm
```

The command line follows `fcc907s` (`-S`, `-E`, `-P`, `-o`, `-I`, `-D`, `-O n`,
`-K ...`, `-model`, `-cpu`, `-INF`, option files, …). Set `INC907` to the
Softune `lib/907/include` directory for the system headers.

## Progress

Progress is measured per function against the original's output for a test
corpus of 35 C files (1659 functions) of real firmware. The corpus is not part
of this repository.

- **Exact** means byte-identical output.
- **Normalised** means identical once `L_n` labels are renumbered within each
  function.

Base flags are `-cpu MB90F549G -model MEDIUM -g`, plus the option in the first
column.

| Mode / option | Exact functions | Normalised | Status |
|---|---|---|---|
| default (`-O 0`) | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity (35/35 files) |
| no `-g` | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity |
| `-model SMALL` | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity |
| `-model COMPACT` | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity |
| `-model LARGE` | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity |
| `-cpu` F2MC-16 / 16F / 16H / 16L parts | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity |
| `-K` ADDSP, EOPT, FCONST, LIB, NOALIAS, NOUNROLL, NOVOLATILE, SBIT, SCHAR | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity |
| `-except`, `-ilm`, `-ramconst`, `-regbank`, `-ssb`, `-xauto`, `-J c` | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity |
| `-INF LINENO`, `-INF SRCIN` | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity |
| **`-O 1`** (optimiser) | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity (35/35 files) |
| `-K SIZE` | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity (35/35 files) |
| `-O 3` | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity (35/35 files) |
| `-O 4` | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity (35/35 files) |
| `-K SPEED` | 1659 / 1659 (100%) | 1659 / 1659 (100%) | parity (35/35 files) |

Some "parity" rows have 34 of 35 files identical even though every function
matches. The remaining file differs only outside the functions.

### Optimiser status

The code generator and optimiser now match the original on every function
and file of the corpus at every optimisation level: `-O 0`, `-O 1`,
`-O 3`, `-O 4`, `-K SIZE` and `-K SPEED`.

Implemented:

- common-subexpression elimination of addresses and scaled indexes, including
  the block-local `MOVEA` form
- register allocation of locals and of compiler temporaries, such as switch
  values and kept addresses
- constant propagation of single-assignment locals, and store forwarding
- jump threading and branch relaxation
- the higher levels' loop optimisations: hoisting, loop rotation and guards,
  and unrolling of counted loops
- many peephole rules

Other known gaps:

- struct returns and jump-table switches are lightly tested, because the
  corpus rarely uses them
- floating point is newer than the rest: its rules come from probe files and
  fuzzing, not from the corpus (see `FLOAT-NOTES.md`)
- the text of `-E`/`-P` preprocessor output, and diagnostic messages

## Using it on your own code

Parity is measured on one corpus. Every rule was worked out by comparing
output for those 35 files with the original's, so "100%" above means 100% on
that corpus, not on C in general. Before using this compiler on other code,
note the following:

- **It only produces assembly.** Object files and firmware images still need
  Fujitsu's assembler and linker (FASM907, FLNK907) and the Softune system
  headers (set `INC907`). None of these are included.
- **Unsupported constructs stop compilation.** Anything the corpus does not
  use may be missing. Compilation then stops with
  `internal error: unsupported construct`. The compiler reports this rather
  than guessing.
- **Other code is not always byte-identical.** On public F2MC-16 code, every
  function matches at `-O 0`, but only about half do at the optimised levels
  (see `docs/progress.md`). The differences are mostly in register choice,
  evaluation order and label numbering. They look equivalent, but that has not been
  verified.
- **Treat the output as untrusted.** Many optimiser rules are heuristics
  that are correct for the corpus. They have not been proven correct in
  general. Check the generated code, or compare it with the original
  compiler's, before putting it on hardware.

The random-program differential tester in `tools/fuzz/` is the intended way
to widen coverage. It compiles generated programs with both compilers and
runs them on an emulator.

## Towards a self-contained toolchain

The compiler produces assembly. The assembler, linker, S-record converter,
runtime library and startup code in `asm/` (see [asm/README.md](asm/README.md))
take it from there. With them, the firmware image used as the reference has
been rebuilt byte for byte with no Softune tool. What is still missing for
a toolchain with no Fujitsu software:

**Compiler**
- [x] Byte-identical output at `-O 0`, `-O 1` and `-K SIZE` on the corpus
- [x] Byte-identical output at `-O 3`, `-O 4` and `-K SPEED` on the corpus
- [x] Floating point: `float` and `double`, checked against the original
      with probe files and fuzzing (see `FLOAT-NOTES.md`)
- [ ] Wider testing beyond the corpus (in progress): fuzzing against the
      original, a second private code base, and public F2MC-16 code (see
      Acknowledgements; figures in `docs/progress.md`)
- [ ] `-c` without FASM907S: the driver still calls the original
      assembler to make objects (`fasm907` can now take its place)

**Assembler (replacement for FASM907S)**
- [x] Every instruction form and addressing mode encoded, checked against
      the original's listings
- [x] Directives used by compiler output and hand-written code (`.SECTION`,
      `.DATA.*`, `.RES.*`, `.ALIGN`, `.EQU`, `.GLOBAL`/`.IMPORT`, …)
- [x] Debug directives (`._LINE`, `._SYMBOL`, …) accepted
- [ ] Debug information emitted from them
- [x] An object format of our own, with sections, symbols and relocations
- [ ] Objects byte-identical to the original's

**Linker (replacement for FLNK907S)**
- [x] Section placement (`-sc`), ordering and alignment as the original
      does it
- [x] Symbol resolution, and relocation of every field kind (8/16/24-bit,
      bank bytes)
- [x] Map file (our own layout)

**Converter (replacement for F2MS)**
- [x] Motorola S-record output matching the original's
- [ ] Raw binary output

**Runtime library and startup**
- [x] Integer helpers the compiler calls: `MULL`, `MULUL`, `DIVW`,
      `DIVUL`, `MODW`, `MODUL` (and `DIVL`, `MODL`)
- [x] `memcpy`, `memset`, `memcmp`
- [x] The rest of the C library the headers declare: all 181 functions,
      floating point included, in all four memory models (`asm/lib/`, notes
      in `asm/LIB-NOTES.md`)
- [x] Floating-point helpers the compiler calls (`asm/lib/rtlfp.asm`,
      `asm/lib/rtlfpc.c`), checked against the original's library
- [x] Startup code: stack, copying initialised data, clearing
      zero-initialised data, calling `main`, reset vector
- [x] Interrupt vector table (`#pragma intvect` and `defvect`, as the
      original)
- [x] Headers: freely licensed replacements for the standard headers and
      MCU register definitions (`include/`)

**End-to-end check**
- [x] Rebuild a complete firmware image with only these tools, and confirm
      it is byte-identical to one built with the original toolchain

These tools are to be built in the same black-box way as the compiler:
from the original tools' outputs and Fujitsu's published documentation,
without disassembling Fujitsu's binaries or libraries.

## Layout

| File | Role |
|---|---|
| `src/main.rs` | driver: `fcc907s` options, option files, `-E`/`-P`/`-S`, runs FASM907 for objects |
| `src/pp.rs` | preprocessor |
| `src/lex.rs`, `src/parse.rs`, `src/ast.rs` | C front end and semantic analysis |
| `src/codegen.rs` | code generation, debug-symbol walk, branch relaxation |
| `src/opt.rs` | optimiser: CSE, register allocation, jump threading, peephole |
| `src/dbg.rs` | `._BTYPE` / `._SYMBOL` / `._TYPED` debug records |
| `src/size.rs`, `src/sizes.tsv` | instruction sizes (measured from FASM907S listings), for the `BRA`/`BRA16` choice |
| `tools/softune.sh` | runs the original tools under Wine (`SOFTUNE=~/opt/softune907`) |
| `tools/golden.sh`, `tools/variants.sh` | build reference output from a C source tree (`DECOMP=...`) with the original compiler |
| `tools/compare.py` | compiles the corpus with ours and compares per function (`-x` exact, `VAR=O1` for a variant) |
| `tools/probe.sh`, `tools/pbatch.py` | run C snippets through the original to work out its rules |
| `tools/fuzz/` | random-program differential testing against the original |
| `asm/` | assembler (`fasm907`), linker (`flnk907`), S-record converter (`f2ms`), runtime library and startup code; see `asm/README.md` and `asm/NOTES.md` |

## Workflow

```sh
DECOMP=/path/to/sources tools/golden.sh   # once: reference output under golden/
tools/variants.sh                         # reference output for each option set
python3 tools/compare.py -x               # exact comparison, default options
VAR=O1 python3 tools/compare.py -x        # the same for -O 1
python3 tools/compare.py foo              # first differing function in foo.c
```

`golden/` holds output derived from the reference sources. It is gitignored
and never committed.

## Acknowledgements

Besides its main corpus, the compiler is tested against F2MC-16 C code
that its authors have published on GitHub. Each file is compiled by the
original compiler and by this one, and the output is compared. Thanks to
the authors of:

- [alex262/MB90F591](https://github.com/alex262/MB90F591)
- [alex262/MB96F330](https://github.com/alex262/MB96F330)
- [MXenZen-zz/MB90F387S](https://github.com/MXenZen-zz/MB90F387S)
- [poolborges/opentcp](https://github.com/poolborges/opentcp)
- [Echtzeitsysteme/tud-cpp-16FXlib](https://github.com/Echtzeitsysteme/tud-cpp-16FXlib)
- [keizerjohnd/MB90F387S-4-bit-LED-increment-counter](https://github.com/keizerjohnd/MB90F387S-4-bit-LED-increment-counter)

Their code is used only as test input. It is not part of this repository
and is not redistributed here. It stays under its authors' own terms.

## Licence

MIT. See [LICENSE](LICENSE). The licence covers this repository's code only:
it grants nothing in Softune or in any reference sources or output used to test
against it.
