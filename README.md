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
| `-O 3` | 1628 / 1659 (98.1%) | 1646 / 1659 (99.2%) | in progress |
| `-O 4` | 1631 / 1659 (98.3%) | 1650 / 1659 (99.5%) | in progress |
| `-K SPEED` | 1631 / 1659 (98.3%) | 1650 / 1659 (99.5%) | in progress |

Some "parity" rows have 34 of 35 files identical even though every function
matches. The remaining file differs only outside the functions.

### Optimiser status

The non-optimising code generator covers everything the corpus uses, and
`-O 1` and `-K SIZE` now match the original on every function and file.
Current work is on `-O 3`, `-O 4` and `-K SPEED`.

Done so far:

- common-subexpression elimination of addresses and scaled indexes, including
  the block-local `MOVEA` form
- register allocation of locals and of compiler temporaries, such as switch
  values and kept addresses
- constant propagation of single-assignment locals
- jump threading and branch relaxation
- many peephole rules

Remaining gaps:

- register allocation: which local gets which register, and when a parameter
  or global address is promoted to a register
- hoisting of `__far` table addresses, which needs long register variables
- the loop optimisations of the higher levels

Other known gaps:

- floating point, struct returns and jump-table switches are lightly tested,
  because the corpus rarely uses them
- the text of `-E`/`-P` preprocessor output, and diagnostic messages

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

## Licence

MIT. See [LICENSE](LICENSE). The licence covers this repository's code only:
it grants nothing in Softune or in any reference sources or output used to test
against it.
