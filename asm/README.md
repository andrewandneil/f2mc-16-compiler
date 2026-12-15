# f2asm: assembler, linker and S-record converter for the F2MC-16LX

Three command-line tools that take the place of Fujitsu Softune's
FASM907S, FLNK907S and F2MS for the F2MC-16LX (MB90540/545 series), plus a
runtime library and startup code for programs built with `fcc907`.

They are black-box reimplementations: every rule they follow was taken
from Fujitsu's published documentation or from running the original tools
on inputs we wrote and reading their outputs. `NOTES.md` lists each rule
with its source.

What "the same" means:

- **fasm907** assembles the same machine code as FASM907S, with the same
  errors and warnings, but writes its own object format (below).
- **flnk907** places sections and resolves relocations as FLNK907S does:
  same bytes at the same addresses, `-sc` placement included.
- **f2ms** writes the same S-record file as F2MS, byte for byte.

## Building

```sh
cargo build --release -p f2asm
```

The binaries are `target/release/fasm907`, `flnk907` and `f2ms`.

## Use

```sh
fasm907 [-o FILE.obj] [--dump FILE] FILE.asm
flnk907 [-o OUT.abs] [-m MAP] [-Xm] [-sc SPEC]... [-e ENTRY] [-ro/-ra AREA] FILE.obj...
f2ms    [-o OUT.mhx] FILE.abs
```

Softune options that do not change the output (`-cpu`, `-a`, listing
layout and the like) are accepted and ignored, so existing build scripts
work unchanged.

- `--dump` writes one line per source statement (line, section, location,
  bytes, relocation flags); `tools/asmprobe.py` compares it with a FASM907S
  listing.
- `-sc` takes FLNK907S's syntax: `NAME=ADDR` places a section, and names
  that follow without an address are placed after it, in order
  (`-sc CODE=0xFF0000,CONST,INIT=0x400,DATA`). Sections that `-sc` does
  not mention follow the last placed one, in order of first appearance.
- Libraries named by `.LIBRARY` are not searched: link
  `lib/rtl907.obj` (assembled from `lib/rtl907.asm`) explicitly.

## Object format (`.obj`)

A text file, one record per line:

```text
F2OBJ 1
MODULE name
SOURCE file.asm
LIBRARY lib905m.lib
SECTION index name kind ALIGN=n|LOCATE=0xADDR SIZE=0xN
DATA section offset hexbytes
FIX section offset kind line rpn...
SYM name G|L ABS value
SYM name G|L REL section offset
EXTERN name
END
```

- `DATA` records come in the order the assembler emitted them and are cut
  where FASM907S cuts its own data records (at most 255 bytes; see
  NOTES.md). F2MS's line breaks follow those cuts, so keeping them is what
  makes the S-records identical.
- `FIX` gives a relocation: the field kind, the source line for the
  linker's messages, and the value as a reverse Polish expression.
  - Kinds: `u4`, `u8`, `s8`, `u16`, `u24`, `u32`, `dir8` (direct-page
    low byte), `j16` (JMP/CALL within the bank), `pc8@E` and `pc16@E`
    (branch displacement from offset E), `bitN` (a bit address: the bit number goes
    into the low 3 bits of the opcode byte at the fix's offset, the byte
    address into the N bytes after it) and `bitdir` (the same with a
    direct-page address).
  - Terms: `#value`, `Ls:off` (label: section s plus offset), `Xname`
    (external), `Ss` (start of section s), `Nname` (start of another
    module's section), `Zname` (SIZEOF).
  - Operators: C's binary operators, `neg`, `pos`, `~`, `!`, and `bnksym`,
    `bnksec`, `page`, `bitadr`, `bitpos`.

## Load module format (`.abs`)

```text
F2ABS 1
SECTION name kind start size
SYM name value
DATA address hexbytes
ENTRY address
END
```

`DATA` records are in output order: module by module, each module's records
in emission order.

## Runtime library and startup

- `lib/rtl907.asm`: MULL, MULUL, DIVUL, MODUL, DIVL, MODL, DIVW, MODW,
  memcpy, memset and memcmp for the medium model. Each is written from its
  specification (arguments, results and kept registers, as the compiler's
  call sites show them) and was checked against the behaviour of the
  original library in an emulator; see NOTES.md.
- `lib/rtlfp.asm` with `lib/rtlfpc.asm`: the floating-point helpers
  (FADD, FMUL, FDIV, FCMP, FTEST, the conversions, and the double versions
  FADDL ... ULTOD) for the medium model. The arithmetic is in
  `lib/rtlfpc.c`, compiled by our fcc907 with `tools/mkrtlfp.sh`; the
  results, flags and kept registers match the original library on every
  case tried, including its departures from IEEE 754 (NOTES.md). Link both
  objects with programs that use `float` or `double`.
- `lib/start907.asm`: sets up the system stack, DTB and DPR, copies the
  initial values of initialised variables (DCONST to INIT, DIRCONST to
  DIRINIT), clears DATA, DIRDATA and DIR, and calls `main`. It also supplies
  the reset vector and mode data. The comments at the top list what the
  link must provide. `asm/lib/mklib.py -m small|compact|large` builds the
  other models' start files and libraries (see `asm/LIB-NOTES.md`).

A typical link:

```sh
flnk907 -o prog.abs \
  -sc CODE_start907=0xFF0000,CODE_prog,LIBCODE,DCONST,DIRCONST \
  -sc DIRINIT=0x300,DIRDATA,DIR,INIT=0x400,DATA,STACK=0x1800 \
  start907.obj prog.obj rtl907.obj    # + rtlfp.obj rtlfpc.obj for floats
f2ms prog.abs
```

## Tools

- `tools/asmprobe.py`: line-by-line comparison with FASM907S (oracle 1)
  and of data-record boundaries (`recs`).
- `tools/linkprobe.py`: builds the same sources with both toolchains and
  compares the S-records.
- `tools/oracle2.py`: links each file alone at a fixed address with both
  toolchains (oracle 2).
- `tools/genforms.py`: generates the instruction-form probes.

Running the originals needs Softune under Wine; set `SOFTUNE` to its
folder (see `tools/softune.sh`).
