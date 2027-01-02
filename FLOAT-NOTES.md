# Floating point in fcc907s: notes

Rules for `float` and `double` code, learnt black-box. Each rule says where
it came from:

- **run**: a run of the original compiler (V30L10, under Wine) on a probe
  written for the purpose. The probe is named; the probes are in
  `tests/float/` (see the end).
- **doc**: Fujitsu's published documentation.

No Softune executable or library was disassembled or dumped. The runtime
library has been used only by linking it and watching inputs and outputs.

The code is in `src/float.rs` (a child module of `codegen`), called from
small hooks in `src/codegen.rs` and `src/parse.rs`.

## 1. Formats and constants

- `float` is 4 bytes, IEEE single; `double` and `long double` are both 8
  bytes, IEEE double. Debug type codes: float 11, double 12, long double 13
  (`._BTYPE 11, 4`, `12, 8`, `13, 8`). (run: c01_data)
- Data: `.FDATA.S H'xxxxxxxx` for a float, `.FDATA.D H'xxxxxxxxxxxxxxxx` for
  a double, the IEEE bits in hexadecimal. Uninitialised: `.FRES.S 1` /
  `.FRES.D 1` in INIT, `.RES.B 4` / `.RES.B 8` in DATA. (run: c01_data)
- Decimal literals round to nearest (`0.1` is `3FB999999999999A`,
  `16777217` as a float is `4B800000`). (run: c01_data)
- **-0.0 is never kept in a double**: `-0.0` in double data and in code
  is `+0.0`, and a double's value is flushed before it is converted to a
  float (`float x = -0.0;`, `(float)-0.0`, `1.0 * -0.0` give
  `H'00000000`). A float constant keeps it: `float x = -0.0f;` and
  `-(0.0f)` give `H'80000000`, as does `return -0.0f;`. (run: c01_data
  `fa[2]`, d07_args `g1(-0.0)`, c03_negz, c04_negz2; NOFNEGZ)
- **-K FCONST**: a real constant with no suffix is a `float` (doc: the
  option's help text, "the type of the real number constant without the
  suffix"); `1.0/3.0` is folded in single precision (`H'3FD5555560000000`
  when stored to a double), `1e300` is infinity, `1e-300` zero, and `-0.0`
  is kept in float data. `-K DCONST` (the default) undoes it; the last
  one given wins. (run: c01_data, c04_negz2 at -K FCONST)
- A braced scalar initialiser (`float x = { 2.5 };`) is its one value
  (NOFBRACE; it was emitted as zero before: wrong data).
- **A double below the normal range is zero**: `1e-310` gives 0 (in code and
  data). A float denormal is kept: `1e-40f` is `H'000116C2`.
  (run: d02_const f6, f14)
- Constant expressions are folded at compile time, a float's in single
  precision and a double's in double: `1.0/3.0`, `1.0 + 2.0`, `(float)1.0`,
  `-0.5f`, `4294967296.0 + 300`. (run: c01_data, d02_const, d10_cpush)
- A double constant in code is two long loads: stored low long first, pushed
  high long first. A long zero pushed is one word pushed twice
  (`MOVN A, #0; PUSHW A; PUSHW A`); other longs by the usual constant load
  and `PUSHW AH; PUSHW A`. (run: d02_const, d10_cpush)

## 2. The double machine

A double never lives in A. It is computed on the stack (run: s01_arith,
d04_expr):

- **push** from memory: `MOVL A, m+4; PUSHW AH; PUSHW A; MOVL A, m; PUSHW
  AH; PUSHW A` (high long first, so the stack holds the double in memory
  order). The high half is written as the operand's text plus `+4`
  (`_s+2+4`, `@RW3+-8+4`, `@RW0+2+4`). (run: d05_mem)
- **push negated** (a subtraction's right operand, `-y`): `MOVL A, m+4;
  SWAPW; XORW A, #32768; PUSHW A; PUSHW AH`, then the low long as usual.
  (run: s01_arith f7, d06_order f15/f16)
- **pop** to memory: `POPW A; POPW AH; MOVL m, A; POPW A; POPW AH; MOVL
  m+4, A`. A store through a pointer computes the address after the value
  (into RW0). (run: d05_mem f6-f8)
- helpers: `FADDL`, `FMULL`, `FDIVL` (subtraction is `FADDL` with the right
  operand negated; `FSUBL` is declared but `FADDL` is called) take two
  doubles and leave one; `FCMPL` takes two and sets the flags (unsigned
  branches, as `FCMP`); `FTESTL` takes one. `DTOI`, `DTOUI`, `DTOL`,
  `DTOUL`, `DTOF` take one and leave the result in A. `ITOD`, `UITOD`,
  `LTOD`, `ULTOD`, `FTOD` take A and push the double. A char converts by
  `ITOD`. (run: s01_arith, s02_conv, s03_cmp)
- A comparison with zero is `FTESTL` (`FTEST` for a float).
  (run: s03_cmp f9, f14)

### Operand order and temporaries (run: d06_order, d08_temps, d09_temps2)

For `a op b` ("heavy" = evaluating it calls a function or a helper, a
float/double conversion included):

- b not heavy: push a, push b (negated for `-`).
- b heavy, op commutative (`+`, `*`): a heavy goes to a temporary first;
  then b is pushed, then a (from its temporary).
- b heavy, op `-` or `/` (and comparisons): a heavy goes to a temporary,
  then b to a temporary, then both are pushed in order.
- Temporaries are 8-byte frame slots laid out after the word-aligned locals
  (before byte locals and arrays). The lowest free slot is taken; a slot is
  freed when its value is pushed back. A discarded double result (`fd();`)
  is stored to a slot that stays taken to the end of the function.

### Assignment (run: d01_move, d04_expr, s01_arith)

- `x = y` (both in memory): an 8-byte block copy, `MOVSI DTB, DTB` even for
  locals. A computed source address is put in a register first (RW0), the
  destination's before it if that is computed too (RW0, RW1).
- `x = const`: two long stores, low long first.
- `x = -y`: the top byte flipped, then 7 bytes copied: `MOV A, @RW1+7;
  MOV A, #128; XORW A; MOV @RW0+7, A; MOVW A, RW0; MOVW A, RW1; MOVW RW0,
  #7; MOVSI DTB, DTB`. `x = -(expr)`: the value into a temporary first.
- `x = c ? y : z`: a store in each arm; one more label number is taken than
  used. (run: d04_expr f13, label numbering)
- `y = x++`: x's old value copied to a temporary, `x = temp + 1.0`, then
  `y = temp`. (run: d04_expr f18)
- `x op= y`, `x++`: as `x = x op y`; `--x` adds `-1.0`.

### Calls and returns (run: s04_call, d03_ret, d07_args)

- Arguments are pushed right to left; a double is 8 bytes. A float passed
  without a prototype (or in the `...` part) is converted to double.
- Arguments up to the last one that calls something are evaluated first,
  left to right: a double into a temporary (copied if in memory), a float
  into RL0, a constant not at all (pushed in its turn).
- A function returning a double: the caller reserves 8 bytes when the
  arguments take fewer (`ADDSP #-(8-n)`), passes in A the address of the
  argument block's top 8 bytes (`MOVW A, SP; MOVN A, #k; ADDW A`), and
  after the call drops all but those 8 bytes, which hold the result.
- The callee keeps A on the stack (`PUSHW A` after the register saves, as
  for a struct result) and stores through it: a variable `MOVW A, SP; MOVW
  A, @A; MOVW RW4, A`, high long first; a computed value from the stack
  through `@(SP+8)`; a constant through RW0.

### Far data (run: -model LARGE on every probe, and l01_cp to l11_psts)

With data far, the original copies doubles with MEMCPYFF (count, source
far address, destination far address pushed in that order, then `ADDSP
#10`) wherever the near model reads one through a pointer or by name:
- A double read from anything but a named variable (a member, through a
  pointer) is first copied to a slot of its own; the slot is then read.
- A computed result is popped into a slot and copied to the destination;
  at -O 1 a named variable is popped into directly. A destination with a
  computed index has its index set aside in RL0 unscaled first, scaled
  after (`MOV R0, #3; LSLL A, R0; ADDL A, #_g+d`).
- The result slot is the highest free one among those the function has
  used; a commutative operator's spilled left operand and argument
  copies are held until the statement ends.
- `-x` is not FNEGL: the sign byte is flipped from the source to the
  destination through RL2 and RL0 (`MOV A, @RL2; XORW A, #128; MOV
  @RL0, A`) and the other seven bytes copied by MEMCPYFF; into a slot of
  its own when it is an operand.
- A returned double is stored through SPB (`MOVW A, SPB:@A`, `MOVL
  SPB:@RW4+4, A`); a member or negation goes through a slot first.
- `.GLOBAL MEMCPYFF` is printed once per kind of copy (name to name, from
  a pointer, to a pointer, a negation), at the first use of each.
- The bank for a stack adjustment's statement is set after the `ADDSP`;
  for a float binary operator it is named after the left operand even
  when the right one is read first; and a `0/1` value made by branches
  keeps the current bank (`MOVN A, #1; Bcc L; MOVN A, #0; L:` then the
  store).
- A double constant stored through a far pointer: the pointer in RL0, ADB
  from RW1, the low long first (`MOVL ADB:@RW0+2, A`, then `+2+4`). A
  call's double stored through one: the pointer set aside in RL0 before
  the arguments, the result popped into a slot and copied to `RL0+d`.
- Floats: an operand read through a far pointer is made in source order,
  the left kept in RL0 (or, for a commutative operator whose left only is
  so read, put in RL2 first); a helper-made right side is made first and
  kept in RL0 (RL2 when RL0 is taken), the left's pointer then in RW7.
  `x op= y` through a far pointer at -O 0: the pointer in RL0 and ADB set
  again from RW1 before x is read and before the store; x read first into
  RL3 when y reads far data. A float converted to a byte keeps its
  EXT/ZEXT when stored to a far variable (the store is after `SWAPW`).
- -O 1: a double copied into a named variable goes there at once, with
  no slot; an element's index is made in its place, not set aside first
  (l23_o1cp). No RW0 save is made about a far double or struct copy
  (MEMCPYFF does not count in RW0) (NOFDCNOSAVE, NOFARNOSAVE; l20_o1z,
  l22_fblk).
- Held call arguments: neither the "zero constant" hold nor the rule that
  holds a double lvalue in RL3 applies with far data (l16_fdcall).
- A long or float made by a helper (FMUL, MULL, DIVL...) stored to a far
  element with a computed index: the index first (RL0, scaled into RW0
  after), the value then kept in RL3 (NOFARIXH; l21_fixh). A left
  operand held over a right side that needs RL0 goes in RL3 (s06_floc
  f5). The bank of a long helper's left operand is named as for floats
  (l17_lcall).
- A helper's double result popped into a far variable has its bank set
  between the call and the pops (`CALLP FADDL; MOV A, #bnksym _x; MOV
  ADB, A; POPW A; POPW AH; MOVL ADB:_x, A`) (NOPOPBANK; d08_temps); a bank set straight after a CALLP whose result goes to an
  RL register keeps the result in RL0 about it (NOCALLKEEP).
Switches: NOFARDOP (all of it), NOFARDTMP, NOFARO1CP, NOFARNEG, NOMCKIND, NOBNKHINT,
NOVALJOIN, NOADDSPB, NOFARIXPRE, NOFARDK, NOFARDPTR, NOFARFOP, NOFARFORD,
NONEGSINK, NOFTOBXF, NOFARIXH, NOPOPBANK, NOCALLKEEP, NORL2SINK,
NOFARLCOMP, NOFARLVAR, NOFARLCAST, NOFARBLKCALL, NOFARCONDO1 (-O 1: a ?:'s
double arm popped straight into the ?:'s temporary, no slot: o12_cframe),
NOFARPIXC (`pf[k] = f(...)`, a long or float: pointer in RL0, scaled
index in RL3, call, value in RL2, the sum into RW0 and ADB: s09_pcall
g6), NOFARLCALL, NOLONGHERE, NOVIAPTRBIT, NORLMEMF, NOREGOPSINK, NOFARPRERT, NOFARFKL.

### Double temporaries: which slot

Worked out from thirty gold sequences (wc probes, `-O 0`): a double
temporary takes the highest free slot of those used so far, a new one
only when none is free. The right operand of an operation whose left
operand is in a slot takes a slot too (the highest free, else a new
one), though its value stays on the stack. The frame holds only the
slots some code uses. So `d = (b * c) + (double)gi` three times takes
-8, then -16 twice: the first statement's right value took -16, and -16
is the highest free slot from then on. Switches: NOSLOTHI, NOSLOTHID.

A converted operand times (or plus) a negated double variable, `gff =
gff * -b`, `gff += -b`, `gi = gff * -b`, also takes two slots and gives
them back unused: the next statement's first slot is the higher of the
two (-16 before -8), while a statement with one slot still gets -8 and
the frame does not grow (LINK #0 for that statement alone). So the frame
holds only the slots some code takes, closing up over the others
(NOFNEGHID, NODTCOMPACT; probes l56 h3-h5, h7 and l57 k1-k12, found by
cutting fuzz seed 905 f5 down at -K SIZE: `gff *= (-b)` before the
return swapped its two slots).

### A double read through a pointer, left of a worked-out right operand

`x op y`, x an element, member or `*p`, y worked out: x is copied to a slot
first only when the value is stored to a double (`gdd = pd[2] / (b + a)`).
Returned, converted to a float or an integer, or tested, y is worked out
first and x pushed from where it is (NOSNAPCTX; probe l59 c1-c8 at -O 0,
the same at -O 1 and -K SPEED, l61 b1-b7; fuzz seed 973). A leaf a
reordered chain put first is still copied first (l50 h1).

### A float at a fixed address before a ?:

`x op y` (or `x op= y`) on floats, with x an array element or member at
a fixed address and y arithmetic over one ?:: x is read first and
copied to a frame temporary of its own. At -O 0 that temporary comes
after the ?:'s; when optimizing, it comes before. A named variable x
is read in place (NOFQCOPY). At -O 1 the ?:'s value is stored to its
temporary at the join before `MOVL RL2, A` (NOLCSEJOIN).

### -O 4: chains of * / and + - reordered (src/freassoc.rs)

At -O 4, -K SIZE and -K SPEED (not -O 3) the original reorders a chain of
float or double operations of one family (`*` `/`, or `+` `-`). The order
changes the last bit of results, which is how the fuzz found it (seeds
446-458 at -O 4, 506-526 at -K SPEED). It was worked out from the
original's output on probes l32_ra to l32_rh, run at each level. A leaf
is plain (a variable or a constant) or worked out (an array element, `*p`, a
member, a conversion); worked-out leaves are computed first and applied
last. With x, y, z, c plain:

- `(x op1 y) op2 z` becomes `(z op2 x) op1 y` for `*` `+`, `(x op2 z) op1 y`
  for `/` `-`; a constant z stays on the right: `(b * g) / 36.0` is
  `(b / 36.0) * g`. A chain on the left is unwound term by term:
  `((a * b) * c) * d` is `((d * b) * a) * c`.
- `x op1 (y op2 z)` becomes `(y op1 x) op2 z` for `*` `+`, `(x op1 y) op2' z`
  for `/` `-` (op2' the inverse).
- `(a op b) op (c op d)`, one commutative op: the plain leaves first, the
  first two swapped, then the worked-out ones, last first. With fewer
  than two plain leaves it is left alone.
- Left alone: the outer right operand (or, for a chain on the right, the
  outer left) worked out, both inner operands worked out, anything
  involving 0.0 (folded elsewhere), calls, assignments, volatile.
- No-op casts (`(double)(b * g)`) do not stop a chain.

Worked-out double leaves are made first, into a slot: for a
commutative op by putting them on the left (NOFHOIST), and for `A - h`
or `A / h`, with A a same-family operation over plain leaves and h a
conversion, by working h out first (NODHOIST). With the outer operand
worked out, a plain commutative inner pair is swapped (`(b + g) - fa` is
`(g + b) - fa`). Deeper right chains: `x op (y op (z op w))` takes x, then
w, z, y with their composed signs; `x op ((y op z) op w)` takes x, then
z, y, w. Probes l35_*, l36_* (all match at -O 4 apart from depth 3,
k5). Switch: NOFREASSOC.

The original reorders in source order: a constant our folding moved to
the right of `+` or `*` (kswap) is put back before reordering (each move
is recorded; NOFRUNSWAP), then moved right again. Two constants the
reordering puts side by side are folded: `((x * 3.0) * y) * 5.0` is
`(x * 15.0) * y`, `(3.0 / x) * 5.0` is `15.0 / x`, but `(x * 3.0) * 5.0` stays
`(x * 5.0) * 3.0` (NOFRFOLD; probes l38, l39).

A chain of one commutative op whose leaves are all plain variables (or
constants, none of them in the first two places), of any shape, follows
one recursive rule (NOFRTREE). Let h(leaf) = [leaf], h of a pair of
leaves = the two in source order, h of a leaf and a chain = rev(h(chain))
then the leaf, and h of two chains = rev(h(right)) then rev(h(left)). The
terms are rev(h(e)), worked left to right, and the first two are then put
in declaration order, latest declared first (`double a, b, c;`: `(a * b) *
c` is `(c * a) * b`; with `double d, c, b, a;` it is `(a * c) * b`). This
was found by running every tree of three to six distinct variables, and
every naming of the three- and four-term shapes, through the original at
-O 4 (probes l42 to l46, 195 functions); the rule matches all of them, and
`(x * y) * (2.0 * (z * 3.0))` (l41 g5) as well. Locals set just before
(l46 k9-k12) are not covered: the original keeps the last one made on the
stack and uses it in place.

The same rule takes `*` with `/`, and `+` with `-` (probes l51 and l52, 41
shapes each, all matching at -O 4). Each leaf carries a sign: it divides
(or is subtracted) when it sits under the right of a `/` (or `-`), the
signs composed down the tree. When the order starts with n of these
negative terms, n of two or more are first combined positively (their
first pair in declaration order) and the first positive term is divided
by (or has subtracted) the result; with n of one the first two terms are
swapped, the positive one first; with none, the first two, if both are
plain variables, go latest declared first. Two constants made adjacent are
folded and a constant on the left moved right, as above; a chain of
constants only is left alone. Switches: NOFRTREEDIV, NOFRTREESUB, NOFRTREEK
(constants), FRTREEK0 (the old exclusion of constants in the first two
places). The declaration-order key is also applied to the first pair of
every other reordered chain (NOFRKEY; probe l50 h10).

Worked-out double leaves in such a chain (an element, `*p`, a member, or
a float or integer variable converted) follow the same rule: the plain
terms are ordered alone, then the worked-out ones are applied last, last
first (NOFRTREEH; probe l54, 62 functions of three and four terms with
one or two of `p[1]`, `p[2]`, and l55, 70 with conversions; all match at
-O 4 but l55 u7, a float product outside the rule). Two or more are made
first, at the statement's start, each into a slot as for a double read
twice (NOFRTREEHS), and read from there. They are made in this order: of
a leaf and a chain, the chain's first, unless the leaf is a conversion on
the left; of two leaves, a conversion first, else left to right. Found
from the order of the slot stores in l54 and l55 (`(p[1] * (p[2] * c)) * d`
makes p[2] first; `(pf[1] * (c * pf[2])) * d` makes pf[1] first; `(c *
(p[1] * fa)) * d` makes fa first). Conversions are included by
NOFRTREEHC. One worked-out copy times a chain of plain leaves is just
swapped, the chain first (`p[1] * (p[2] * c)`), but a conversion there is
still made first into a slot (l32_re e7). Fuzz seed 905 f5 at -K SIZE
(`(pf[1] * (b * a)) * b`) now matches.

The same holds with `/` and `-` and on floats (NOFRTREEHX; probe l58, 60
functions, all matching at -O 4 but v23, v24, a register choice): the
plain terms by the tree rule, signs and all, then each worked-out leaf
with its sign. A double one that divides or is subtracted is copied first
into a slot (NOFRTREEH1); two or more with `/` or `-` likewise, but not
on the right of a compound assignment, which the original leaves alone
(NOFRTREEHS2; probes s14_pend h5, l60 a1, a6). On floats an integer
converted is made first and kept in RL0, the chain made with its
temporary in RL3, then `MOVL RL3, A; MOVL A, RL0; MOVL RL2, A; MOVL A,
RL3` (or `MOVL RL2, A; MOVL A, RL0` for `*` and `+`) (NOFCVTFIRST); an
element through a pointer is read last as it stands. Fuzz seeds 879 (f1
at -O 4) and 901 (f1 at -K SIZE) now run the same.

An operation of the other family over plain objects, at any depth
(`(gs.f - b)` in a chain of `/`, `(a + b) * (c * d)` in a chain of `-`),
is a worked-out leaf too (NOFRTREEHB, NOFROPDEEP; probe l60 a2, fuzz seed
958 f2 at -K SPEED; probe t8 below). What the original does with them,
from probes l64 (60 functions), l65 (80 random chains) and t1-t8:

- Only operations worked out, with fewer than three plain terms: the
  chain is left as written (`c * ((a + b) * d)` is `(a + b) * d * c`;
  `(c * (a + b)) * (d * (a - b))` as written) (NOFROPLEAF; l64 m1-m6,
  m13, m23-m26, m31, m43, m46). With three or more plain terms it is
  reordered as with a conversion (m57-m59).
- Copied first into its slot like a conversion; in the copy each
  commutative pair of plain variables is put latest-declared first (`a *
  b` is made `b a`, `b * a` too) though the same pair alone is not
  (NOFROPKEY; l64 m60, t4, t7, t8). An operation that takes a temporary
  of its own takes it before its slot (NOFOPSLOT; t8).
- Applied after the other worked-out leaves, in the order made
  (NOFROPLAST; l60 a2, l64 m60, t8). The others: with `/`, or any of
  them added, in the reverse of the order made; in a chain of `-` where
  all are subtracted, in the order made (NOFRTREEHR, NOFRTREEHRA; l60 a2,
  a6, l37_fold u4, l64 m45).

l64 now matches entirely at -O 4; l65 has 29 of 80 differing at -O 4
(42 before these rules; none made worse).

Later, from l65 at -O 4 (20 of 80 differ now), each learnt by reading the
original's output for the probe:
- One double leaf that divides or is subtracted, copied first into a slot
  (NOFRTREEH1): its commutative pairs of plain variables made
  latest-declared first too, `(c + d)` pushed `d` then `c` (NOFROPKEY1;
  q14).
- A worked-out leaf times a chain, just swapped (the chain first): an
  operation leaf, double, is copied first into its slot (`gd[1] * d`
  before `(double)gi - c`) (NOFROPSWAPH; q1, q43).
- `x / (0.0-product)`: the product's operands worked out (`(double)gi`
  into a slot, never read), then x pushed and 0.0 pushed as a constant,
  not the 0.0 copied to a slot first (NOFZRIGHT; q6, q35).
- A double element read the same way more than once (`p[1]` thrice) is
  copied once to a slot, so its pointer counts as read once when
  deciding to keep a global pointer in a register (cse_gptrs, three
  reads) (NOGPDBL; q29).
- Slots made in order: a copy through a pointer before an operation
  beside it (`p[1] - (b * b)`: p[1] first) (NOFRORDOPC; q75).
- All the plain terms divide and the one worked-out leaf multiplies
  (`((a - c) / d) / (c * d)`): the leaf copied first into a slot (its
  pairs latest-declared first), divided by the divisors' product, its
  first pair latest-declared first: `slot / ((d * c) * d)` (NOFRDIVALL;
  q48; l77k v1, v2, v4).
- An element read again inside an operation leaf (`(d - gd[1] / d) -
  (gd[1] + c)`) counts as neither a worked-out leaf nor a plain term:
  fewer than three plain terms, the chain left as written (NOFROPDUP; q11,
  q61; l77k v5-v7). Read again only as another term of the chain, it is
  reordered as before (q24).
- Under a zero product, a plain global double is not copied to a slot
  (`0.0 * d`, `(c - c) * d`); an element is (`gd[1] * 0.0`) (NOZMEMGV;
  probe l77l, all levels).
Probe l77k (18 variants written after these rules, to test them) matches
at every level.
- Wrong code in the existing compiler, master too, every level (fuzz
  seed 1482 f1 at -O 4): a comparison's value tested, `if ((b >= b) *
  1)`, `if ((a < b) * 1)` on ints too. The 0 or 1 is made with `MOVN`,
  which sets no flags, and the `BEQ` after the join read the flags the
  comparison left: on one path the opposite answer. The original tests
  it with `NEGW A`; now so do we (NOBOOLT; probe l77o c1-c3, c6, c7, c9,
  c11). `!(b < c)` of floats as a value is made with its branch inverted,
  `BNC` (NOLNOTCMP; c8). Left: c6 at -O 0, where the original drops the
  `+ 0` and we add it (`MOVN A, #0; ADDW A`, valid). Debug switch
  DBGBRBT="BEQ L_23" prints a backtrace where that branch is made.
- Float values shared over statements (src/fcse.rs, NOFCSE; learnt from
  the original's output, probe l78e): at -O 1 and up a double value made
  of locals, parameters and constants with negation, the four operations
  or conversions, the same in two or more statements of a block with
  none of its variables written between, is worked out once into a frame
  double (`.fc`) set before the first: `gd[0] = -b; return -b;` sets
  @RW3-8 to -b by the sign-byte copy and stores and returns it (c1, c2,
  c7, c8, even with a store to another global between); `b * 2.0` twice
  is one FMULL (c4). Not one reading a global (`-gx` twice: c5). Wrong
  code before (fuzz seed 1579 f5 at -O 4): `gf[k & 3] = -b; return -b;`
  returned -b by the original's direct form (sign byte, then a 7-byte
  MOVSI from the parameter), but the caller passes the result's place
  over the arguments, two bytes above b, so the copy ran over its own
  source; the original, sharing -b, copies from its temporary. (Its
  direct form has the same hazard whenever b is not shared: n2.) Floats
  are open: the original holds a shared float in RL0 (c3, c6, and the
  conversion `(float)-b` shared whole), our allocator has no float
  temporary yet.
  The sharing is done before -O 4 reorders chains (fcse::early, run in
  opt::optimize): `gd = b * b; return a / (b * b) / a;` is `(a / a) /
  gd` (probe l78g ea). When the first statement stores the value whole
  in a double variable (a global, or a local whose address is not
  taken), the later ones read that variable, provided nothing between
  could change it: no call, no store through a pointer (stores to other
  named objects are fine) (NOFCVAR; l78g e1, e2, e4, e7, e8); an element
  or a member gets a temporary (e5, e6), as does a call between (e3).
  When the variable is stored again first (`gd = b * b; gd = gd + 1.0;`)
  that first store is dropped and the reads up to there read the
  temporary (NOFCDEAD; e9 runs the same, but our store of the temporary
  keeps the value on the stack where the original pops and pushes it:
  open). The key is fcse's own: opt::sx leaves out a float constant's
  value (and keys a conversion by size only), so `b * 3.0` and `b * 5.0`
  were one key, wrong code in the first version (l70z z6); probe r30
  (values differing only in a constant) runs the same at every level,
  on master too. The temporary is a local of its own: laid over the
  statement temporaries, as the other frame temporaries are (NOLCOVER),
  a statement's slot was made over it before its last read (wrong code
  in the first version: fuzz seeds 1596, 1609 at -O 4).
- -O 4, a chain of `/` whose plain terms all divide, one worked-out term
  the dividend, with constants among the divisors or worked-out divisors
  too (NOFRDIVALL2; probe l78f, learnt from the original's output): all
  the worked-out terms are made first into slots in source order; the
  plain divisors' product (first pair latest declared first, a constant
  moved right) times the worked-out divisors inside the right of a `/`;
  the dividend divided by that; then divided by the worked-out divisors
  on the chain's left spine: `(((double)fa / b) / b) / ((double)(fb * fc)
  * 7.91)` is `fa' / (((b * b) * 7.91) * F)`, `(((double)fa / b) / c) /
  gd[1]` is `(fa' / (c * b)) / gd[1]`. A float operation of plain
  objects converted to double counts as a worked-out term (NOFRTREEHF).
  Fuzz seed 1582 f4 (a different last bit) now runs the same.
- A float store of a negated zero the folding made (probe l78h, learnt
  from the original's output): `gf[2] = -(a - a)` and `-(x * 0.0f)` with
  x worked out store +0.0, as doubles already did (NOFNEGZST,
  NOFNEGZST2); inside an operation the negation is kept and made at run
  time (`-(gx * 0.0f) + 1.0f`, nc: still open, our order of the FADD
  operands and our folding of the sum differ). After an integer global's
  constant is carried in, a float stored as x * (that 0 converted) is
  +0.0 and x is not read, `(float)gdd` included (NOFZLATE, float.rs
  zero_late; p1-p4; a written 0.0f keeps a worked-out x: nb). Fuzz seed
  1681 f1 at -O 1 stored -0.0 where the original stores +0.0.
- -O 4: a `?:` of doubles in a chain is a worked-out term (NOFRTREEHQ;
  probe l78i f, g; fuzz seed 1694 f3 at -K SPEED, a different last bit):
  `180.0 * ((gi ? b : 99.0) * (b * a))` is `((b * 180.0) * q) * a'`. The
  values now agree; the original makes the `?:` first, then a' into a
  slot, then the product, and ours makes the product first (open).
- Where a shared value is set (probe l78j, gold probes u15-u18, learnt
  from the original's output): not in a statement before its first
  reader but where it is first read, stored and pushed back, as a
  written `(t = E)` is: `POPW A; POPW AH; MOVL @RW3+-16, A; ...; PUSHW
  AH; PUSHW A; MOVL A, @RW3+-16; PUSHW AH; PUSHW A` (NOFCINPLACE; j4);
  set before the statement still when that statement reads it twice. A
  run also passes over statements of expressions alone: a block, an
  `if` on a constant other than 0 (NOFCPASS; j3, fuzz seed 1740 f3 at
  -O 4, a different last bit). A chain holding a shared value is not
  reordered at -O 4: `P * (G / (a' * 820.109))` is made in source order
  (NOFRFCKEEP, freassoc walk; j3).
- A double assignment used as a value, `b * (t = a * 3.0)`, the target a
  variable (NODASSIGNV; u15 v1): -O 1 and up the value is pushed, stored
  and pushed back (not the stack copy `MOVSI SPB, SPB` a statement's
  store read by the next uses: w1, w2). We refused it before at every
  level (`???	double value`), master too. -O 0 is still refused: there the
  original stores to a statement temporary, copies that to t (MOVSI)
  and pushes from the temporary (open). A float or double local assigned
  within an expression is named `._SYMBOL "t", V, 12, A, 0`, not in RW0
  (NOFEMBSYM, fcse::embedded; u18 z1-z5); its later dead stores are not
  dropped as the original drops them (z2, z4: open).
- A double stored to a member or through a pointer and read again
  (dstore_fwd): the read need not be in the next statement; statements
  between that neither read it, nor call, nor store where it could be
  are passed over (NODSTFWDGAP; u17 y4), and the reading statement may
  be the first of a block or of an `if` on a nonzero constant
  (NODSTFWDIN; y1-y3). Before, `gs.d = b * a; if (1) { gu = gs.d; }`
  stored gs.d directly and read it back.
- Debug lines, open: a folded `if` on a float constant (`if (5.55)`),
  when code comes before it, has its line given again just before the
  function's closing line, as do the lines of statements before it whose
  code was dropped (u19 m1, m3, m4, m6, n4, n7-nb, nd, ne; not m2, n5,
  where the `if` is the first code; j3 in l78j). Not matched yet.
- Wrong code fixed (fuzz seed 1813 f0 at -O 3): a `?:` of two double
  copies (`gdd = c ? gd[(k + 1) & 3] : -((double)k / a)`) shares the
  copy's tail `MOVSI DTB, DTB; POPW A; MOVW RW0, A`; the first arm's RW0
  save and count were renamed RW7 by the finalisation (opt.rs, a block
  copy's count kept in RW0 only when the copy and its restore were in a
  straight line), so the shared MOVSI counted with k and ran over the
  globals. The arm that branches to the tail is now kept as it is
  (NOMOVSBRA).
- Wrong code fixed (fuzz seed 1790 f3 at -K SIZE): `gd[(k + 2) & 3] +=
  ((-b) - a)` holds the element's index in RW1 (ix_pin); the negated
  copy of b went through RW1 and RW4 and lost it, the store going to
  another element. With the index held the original copies through RW4
  and RW5 (-O 0: RW0 and RW4) (NODNEGIX1; probe l78j j5).
- Wrong code fixed (fuzz seed 1851 f4 at -O 4, from the in-place set
  above): `float x2 = (k ? b : a);` read `(double)a` first in the `?:`'s
  second arm, so the shared value was set there only and the later reads
  read it unset when k was not 0. The original converts a in the arm by
  itself and shares from the first statement that always reads it
  (NOFCFIRSTA; probe l78k k7); the set is made in place only when that
  read is not in a `?:` arm or the right of `&&`, `||` (NOFCINCOND).
- Wrong code fixed (fuzz seed 1920 f4 at -O 1, -O 3; master runs it
  right): `*pd = (k ? x0 : (b * b))` with k a register variable. pd's
  address was loaded into RW0 before the test (pin_dcond), k was given
  RW0 and the address RW1 by the finalisation, but the first arm's copy,
  kept whole as a block copy that saves RW0 (opt.rs), still read the
  destination as `MOVW A, RW0` and copied to address k. Within a copy's
  span only RW0's save, count and restore now keep RW0; a read of the
  address follows its rename (NOMOVSFIXR; probe l78k k8). The original
  gives k RW1 when RW0 holds the address (k8: still differs, open).
- Wrong value fixed (fuzz seed 1932 f4 at -O 3, master too): `for (j = 0;
  j < 3; j++) { ps->d = (-b) * ((a / a) + (-b)); } gs.d = f2(...);
  return -b;`. The original makes -b once and returns it from its slot;
  we returned it by the direct form (sign byte, then a 7-byte MOVSI from
  b), whose copy runs over its own source (the 1579 hazard). The unrolled
  loop is a block of its own: fcse now takes a block of expressions alone
  as part of the list around it, sharing into and across it, and puts it
  back after (NOFCSPLICE; probe l78k k9). Two temporaries: the latest
  made first, nearest the frame link (NOFCTREV, 1932); k9 has the
  opposite order in the original (open).
- -O 4 chains (learnt from the original's output, probes u21-u24, l78k
  k1-k6; fuzz seeds 1907 f4 at -K SIZE and 1847 f2 at -O 4, a different
  last bit, master too):
  - a root left as written because one operand is negated: the other
    operand is a chain of its own: `((a * b) * 11.2) * (-a)` is
    `((11.2 * a) * b) * (-a)` (NOFRNEGSPLIT);
  - `(double)(float)gul`, converted twice, is a plain object's conversion
    for a worked-out term (NOFRSIMPLE2);
  - a sum of conversions and operations (no `-`): the conversions made
    into their slots first, then the operations, each in source order;
    applied in the same split, conversions first (NOFROPLAST2; u24 v1-v8
    but v7, where a plain term is subtracted and the original applies the
    added conversions in the order made: open).
- -O 4 division chains (fuzz seed 1939 f0, a different last bit; master
  refuses the function; learnt from the original's output, gold u26
  p1-p11, q2-q9, w1-w7; probe l78m):
  - a worked-out divisor on the chain's left spine is multiplied into
    the divisors' product when a product (the right of a `/` a chain)
    follows it, or when a plain divisor comes before it and it is not
    the last; otherwise it divides last, as before: `gc / gs.i / (b *
    gx)` and `gc / b / gs.i / gx` are `gc / ((b * gx) * gs.i)`; `gc /
    gs.i / b / gx` is `gc / (b * gx) / gs.i` (NOFRDIVSEQ);
  - a root left as written whose left is a worked-out conversion or
    operation and whose right is a chain with copies made first: the
    left made first, then the right's copies (NOFRKEPTL, NOFRKEPTLOP;
    `(double)a - ((gc / gs.i) / (1e-10 * b))`);
  - a root left as written for a value shared over statements read on
    its left: its right left as written too (NOFRFCRIGHT; `*pd = a;
    gd[2] = (double)a - (...)`; with the read on the right, w3, p1, the
    left chain is reordered).
  - open: w1, the shared value's slot taken again for a copy after its
    last read (-8 in the original; we take a new one).
- -O 4 chains, two or more worked-out operations among the terms: applied
  latest made first (they are made in source order), after the
  conversions (NOFROPREV; gold u28 s1, s2, s8, s9, `((gd[1] * a) + a -
  fa) - (a - (c * b))` adds c * b, then gd[1] * a; l65 q42, q58, where
  `(c + b)` divides before `(c + d)` multiplies; probe l78n). The probes
  behind "in the order made" (l60 a2, a6, l64 m60) each had one.
- -O 4 and the -K levels, a common factor taken out (new file ffactor.rs,
  before the chains are reordered): `x * y ± z * x` is `(y ± z) * x`
  when both products are of two plain variables of the sum's type (double
  or float, locals, parameters and globals alike) sharing exactly one; the
  others in source order, the shared one last. Not with a constant
  factor, a third factor or an object copied to a slot; -O 3 does not
  (NOFFACTOR, NOFFACTOR4; gold u29 f1-f12, h1-h7; l65 q12; probe l78o).
- -O 4, `*` and `/` chains: an operation term reading an object in
  memory (`p[1] - c`, `gd[1] - c`, `*p - c`) is made into its slot before
  the other operations, each group in the order it had; applied as
  before (NOFRDIVMEM; gold u30 t1-t9, v1-v7; l65 q3; probe l78p). Open:
  v7, `a / ((d - b) * b * (p[1] - c) * c)`, applies d - b first.
- Loops unrolled whole, label numbers (gold u31 a-z3, learnt from the
  original's output; l78b v02): the original numbers the loop's 2 labels,
  the first copy's, 3 more, the rest of the function's, then each later
  copy's at the function's end, 1 label before the first of them and 2
  before each after, and 1 more at the very end for each loop (seen in
  the next function's late numbers: u31 p1, q2-q22) (`if`s in five copies at 40, 47, 52, 57, 62 with the
  function's own labels ending at 33; an `if` after the loop, z3, between
  the first copy and the second). funroll marks the copies; codegen
  numbers them as a partly unrolled loop's (NOFULLUNRLBL). Not float:
  `if (ga[1]) h++; if (ga[1]) g++;` in the copies is one test in ours
  (jump threading, master too), two in the original's (u31 w3).
- Loop line markers with the header over several lines (gold u32 n-s,
  learnt from the original's output; probe l78r). Not float; the suite's
  loops all had their header on one line, where these lines are the same:
  - the step's line is the closing parenthesis's, not the step's own
    (NOFORCPLINE): `i++` on line 8 and `)` on 9 give 9 before the test;
  - at -O 3 the line at a rotated loop's top, past its guard, is the
    for's own line, not the step's (NOROTFORLN);
  - a loop whose body is a loop with no braces gets the same as one whose
    braced body ends in a loop: no step lines after its jump back and the
    inner loop's end label its step's (NOOSBARE);
  - a while unrolled whole: the while's line after the setting, the step
    statement's line after each copy, and only the body's last line once
    for each time round (NOFULLUNRWHL);
  - the counter's final value, when read later, is set straight after the
    last copy's line, with no line of its own, before the step lines
    (NOFULLUNRFIN); line markers no longer stop constant propagation
    (NOPROPMARK), so a `return i` after it still folds to the constant.
  Open: -O 1 `for (..) while (..)` (the step lines kept); a loop around one
  unrolled whole (its own labels and step lines); copies with an `if` in
  them (the step lines spread over the copies' blocks); the original
  unrolls `while (i < g) i++;` and an inner `for (j = 0; j < g; j++)` by 8
  at -O 3 and -O 4, which we don't (also with a global bound or counter
  and the accumulator split eight ways, gold u32 w.c a, e; ext
  ip_checksum_buf and nine more at -O 3).
- -O 3 `i = 0; for (; i < g; i++)`: guarded as `0 < g`, the statement
  before taken as the setting, as a while's (NOFORPREV; gold u32 t.c b,
  c). Only a constant setting of a variable the test reads: not mod
  tuner_ast_add_pi's `levels[i] = lvl;`, nor a parameter's copy (ext
  opentcp wait). A counter that is a global kept through its address
  (`*.g`) is guarded too (NOGUGPTR; u32 u.c). Open: the original's
  numbers for such a loop whose body reads the counter are one higher
  after it (u32 v.c a-c), likely a weighed and refused unroll.
- -O 4 and -K `*p = k ? ga : gb;` with p a local's or parameter's
  pointer: the original compiles it as `if (k) *p = ga; else *p = gb;`,
  p left in its frame slot, the store after the join (`MOVW A, p; MOVW
  @AL, AH`; `p[1]`: RW4 loaded in each arm), the test and arms with the
  statement's line, the store with the next; its labels numbered as the
  conditional's, the spare last (condsplit.rs, NOCONDSPLIT; gold u33,
  probe l78s). A byte keeps the conditional (its value in RW4 first:
  l78s s7, open); `*p += k ? ga : gb` is not split (u33 a9, open).
- -O 0, the same word store through a pointer variable: the pointer
  spilled, then in each arm the value and the store through the slot,
  no ?: temporary (`MOVW A, ga; MOVW A, @RW3-2; MOVW @AL, AH`; `p[1]`:
  RW0 from the slot in each arm); the frame holds the pointer's slot
  alone. A byte keeps the temporary (NOCSPTRW; gold probe l78s s1-s7).
- `gt.m = k ? ga : gb;` (a member at a fixed address) is stored in each
  arm from -O 1, as `ga2[3] = ...` already was, not through a register
  temporary (NOCONDFIXM; gold probe f04_condst b3).
- `ga2[k] = k ? ga : gb;` and `gf[k] = k ? y : x;` (k a parameter, the
  index scaled): from -O 1 the scaled index first into RW0, the value
  left in A, then `MOVW @RW0+_ga2, A` / `MOVL @RW0+_gf, A` after the
  join, no temporary (NOCONDIXS, NOCONDIXF; gold probe f04_condst b6,
  b7). A float ?: left in A has the line again at the join, as a word's
  does, and the closing line is then not repeated after the store
  (NOCONDLAFL; a5, b5, b7). Open: at -O 0 b6 and b7.
- condsplit widened (-O 4, -K): a float as well as a word
  (NOCONDSPLITF; f04_condst a5), through a global pointer not volatile
  (NOCONDSPLITG), and a member through the pointer, not a bitfield
  (NOCONDSPLITM): the pointer loaded in each arm, the store after the
  join (gold u35 t.c t1-t6, m.c m1-m6; probe l78t). A bitfield (m4) is
  not split by the original; ours differs there anyway (open). Only with
  near data and the conditional as wide as the store: `p->e = (int)(b >=
  0 ? b >> 1 : -(b >> 1))`, b long, compact model, keeps its conditional
  (NOCSNEAR; bug case member-cond-shift-crash).
- Fixed: condsplit's if-else takes back one label number (to number its
  labels as the original numbers the conditional's), and placed its own
  label of that number even though nothing branches to it. When the
  number was already an enclosing if's or a loop's label, the output had
  it twice and the assembler stopped (E4106A). Found by the user merging
  into master: the library's `_strinit.c`, `f->bsize = f->bptr != NULL ?
  BUFSIZ : 0;` in an if in a loop, SMALL and MEDIUM at -O 4, -K SIZE and
  -K SPEED (L_27 twice at -K SIZE). The label is now left out when
  nothing in the if branches to it (NOSPLITLAB). Medium `-K SIZE`
  `_strinit` is then identical to the original's output (gold, own copy
  of the library source). Probe l78w (w1, w2): -K SIZE identical; -O 4
  differs only in label numbers (the unrolled w1 uses 12 fewer, and in
  w2 the split if's else is one further on than the original's: open).
  The gate now compiles and assembles every library source in all four
  models at every level (`lib ASM FAIL`), which would have caught it.
- An if-else written without braces as the then arm of an if with an
  else: from -O 1 the original marks the inner if's line again at the
  inner join, before the jump over the outer else (`._LINE 5` / `BRA
  L_27`); with braces it does not, and nor for such an if as the else arm
  (gold u38 a.c, b.c a1-a7, c.c c1-c7; probe l78x). The same for the if
  made by condsplit (l78w w2, -K SIZE). NOUNBRIF. Open: an unbraced loop
  as the then arm (c2, y2 in l78x) has more differences there; l78w w1 at
  -O 4: the original unrolls the loop and keeps both conditionals
  unsplit, with label numbers 1 higher.
- Parameters kept in registers (-O 1 up, gold u38 e.c, h.c, m.c and u39
  q.c, 152 generated `f->m = k; ...` functions, all now identical; probe
  l78y). A parameter read three times or more counting reads through
  narrowing casts is kept whole, as a word (NOPMIXC); one read only
  through casts that are each a stored value is kept whole too, not
  narrowed (NOPNARST). In a function without calls or loops a pointer
  parameter's copy goes after an integer parameter's copy of the same
  weight (NOPPAFTI): k RW4, f RW5. When the pointer is dereferenced at
  offset 0 (`@RWn` needs RW0-RW3) the integer copy goes low as well
  (NOPINLOW): k RW0, f RW1, both saved. Before: 12 of the 152 matched.
  l78y ym8 (three parameters) and u38 h9.c (`return k` beside them) now
  match as well, after NOPDRM and NOLEAFR4P below: l78y is identical at
  -O 1, -O 3, -O 4 and -K SIZE.
- A volatile word on the right of + - & | ^ whose left is a volatile
  word too (`(d->write_index - d->read_index) & d->mask`, ext fifo.c
  fifo_get_used_size; `ga - gb`; `gs.w - gs.r`): the left read into A
  first, then the right into a register, the operation on the register
  (NOVOLOPRL; before, the right was the memory operand). At -O 0 the
  same and the plain-left case, from RW0, saved (NOVOLOPR0). With the
  pointer kept in a register the read goes to the next one (`MOVW RW5,
  @RW4+2`). In a leaf the parameter's copy kept in RW0 no longer stops
  the RW0-to-RW4 move when it is the only variable kept; it moves with
  the scratch, its `._SYMBOL` too (NOLEAFR4P). Beside another kept
  variable it stays (ext ethernet.c outNE2000againbuf: `len` RW0, `buf`
  RW1, as the original). A parameter copied in from its slot when the next
  instruction loads a register through it and A is loaded after: copied
  direct, not through A (NOPDRM). Gold u43 vm.c, vg.c, vr.c (learnt by
  compiling those probes); probe l78z: 39 lines differed at -O 1, -O 4
  and -K SIZE, 29 at -O 0; now 1 (zv7, older: the pointer loaded twice).
- Two operands through pointers (gold u43 sp.c, sp2.c, v7.c, learnt by
  compiling them at -O 0 and -O 1; probe l79a, 137 lines differed at -O
  1 and up, 92 at -O 0, now none). A word less a word: the pointer
  loaded once, as for + & | ^ (NOSUBPP; `p->s - p->m` had p loaded
  twice). A word and a byte (`p->m + p->c`, `p->s - q->c`): the byte
  read first, the word the memory operand, then NEGW A for - (NOPPWB).
  At -O 0 a byte less a byte: both read, `SUBW A`, `NEGW A` (NOSUBPPB).
  From -O 1 two bytes go the general way, the left read into A and kept
  in RW4, the pointer loaded again into RW5 (NOPPBYTE1); the left's
  pointer is then in RW4 too, not RW0 (NOT4PRE).
- A volatile read stored to a local read once, past a global's bit set
  or cleared (`t = DATABUS; IOR = 1; return t;`, ext ethernet.c
  inNE2000again): the read stays where it is and the value is kept in A
  across the bit operations (SETB/CLRB leave A alone), no register, no
  copy (NOFWDVOLB; before, it went through RW4; the read is not moved:
  a plain read is moved after them instead). Gold u47 ia.c, probe l79b:
  26 lines differed from -O 1 up, now none.
- A byte local kept in A (a volatile read held there, as above) and
  ANDed with a constant: `ANDW A, #k`, as a word; a plain byte read put
  straight into the test is ANDed as a byte (NOINAANDW; gold u49 an.c
  n1-n6). In a leaf, a named value last read in an if's test is held to
  the test's farther target (NOBRLIVE), but not against a variable each
  of whose sets (no calls) goes straight to one join, where it is stored
  once from A (NOBRJOINK; `ret` in RW4 beside `rst`, ext Main.c
  get_resetsource, gold u49 rs.c). Probe l79c: 16 lines differed from -O
  1 up, now none.
- A while loop whose test reads a word through a member or a pointer
  (`while (f->n) f->n--;`) and whose body first steps it: at -O 1 and -K
  SIZE the test's value is kept in a register, as for an if's then arm,
  and the body computes from it (NOCSEWT; gold u51 ct.c c1, c4, c5, c8,
  c9, c12, learnt by compiling it at each level). From -O 3 (not -K
  SIZE) the original turns the loop and steps it by DWBNZ, so not there.
  A loop body entered only from the test's branch right after `MOVW RWn,
  A`, nothing falling in: its first `MOVW A, RWn` goes when A is loaded
  again next (NOLOOPA, src/loopa.rs; c6). A pointer stand-in read
  through at no displacement is not sent to RW5 by the leaf loop rule
  (NOPSTLD0; `@RW5` has no such form): l78x y2 now differs only by one
  `._LINE` at -O 1. Probe l79d: 138 lines differed at -O 1 and -K SIZE,
  now 47. Open: `*p` stepped (c3, c11, c10: the store through `@AL`), a
  byte (c7), do-while (c13), and -O 3 up (the DWBNZ form).
- A kept test value read through a pointer variable (in memory) at no
  displacement (`if (*p) (*p)--;`, `if (f->no) f->no--;`, `while (*gp)
  (*gp)--;`): the value goes in RW0 and the pointer is read into RW1,
  `MOVW RW1, p` / `MOVW A, @RW1` / `MOVW RW0, A`, not through `@A`; the
  leaf RW0-to-RW4 move is off for it (NOCTD0, NOCTD0R; gold u53 dp.c
  d1-d6, all levels; also fixes ct.c c3, c11). The NOLOOPA reload drop
  takes plain Bcc branches only (lib gets: after CWBNE the original
  reloads). Probe l79e.
- A parameter pointer's reads for keeping it in a register: `p->m++`,
  `p->m--`, `(*p)--` count two, as `p->m op= k` already did (NOPRMWID;
  gold u54 rm.c e1-e9; `f->f--; f->n = 1;` keeps f in RW4). Probe l79f:
  35 lines differed from -O 1 up, now none; also l79d wc7. Near data
  only: in compact and large a far parameter pointer is not kept for it
  (bug case far-modl-rw0-rl0 get).
- DBNZ/DWBNZ also on a counter through a register at a small
  displacement, `do f->n--; while (f->n);` -> `DWBNZ @RW4+4, L` (NODBNZD;
  gold u51 dw.c w1, w6, ct.c c13). Probe l79g.
- A test on a word member (through a pointer or of a global) whose arm,
  or a while's body, first stores elsewhere a value made from it
  (`if (f->n) f->no = f->n - 1;`, `gx = f->n + 1`, `f->n * 2`): the
  value kept from the test (RW4) and read there, as for a step (NOCSEIFRD;
  gold u56 om.c a1-a8, b1-b3, b5; ct.c c10). Then the parameter is read
  twice, not three times, and stays in the frame. Probe l79h: -O 1 163 ->
  11, -K SIZE 154 -> 0, -O 4 106 -> 6. Open: rb4 (`while (gs.n) gs.no =
  gs.n - 1;`, the original computes gs.n - 1 once before the loop), rb3
  at -O 3+ (the pointer loaded once before the loop).
- `if (*p) (*p)--; else *p = k;` (through a pointer or member, a step in
  the then arm, the else storing the same word): the value kept from the
  test, the step made in A, the two stores one at the join (NOCSEIFTE;
  gold u58 js.c j1, j4, j7-j9). Through a member of a parameter kept in
  a register, the value is given its register first, RW4, the pointer
  RW5 (NOCTTEORD; j5). Probe l79i: identical at every level.
- Wrong code found (master too, 8cc89b3): `x & 0xFF` of a word in a
  register gave `MOV A, RWn`, no instruction (the assembler refuses it,
  E4535A). Now the word is read and `ZEXT` (gold u59 nz.c n3, rv.c r1).
  Exposed by NOCSEIFRD in lib fgetc (`n = stream->rs & 0xFF`). Probe l79j
  (open: n1, n2, r2 reusing A, r3).
- Master's register check (bankchk alloc) counted `PUSHW PS`/`POPW PS`,
  kept about a reload before a branch, as effects, and the flags as lost:
  it refused correct code and the function was made again with its locals
  in the frame (l53 h10 at -K SIZE). The flags are kept and restored in
  the check (NOCHKPS).
- From master's merge (its own binary does the same): ext sdo.c at -O 3,
  labels from resetSDOline numbered 4 lower than the original's (getSDO*
  lost on label names only); an `L_66998` label in that file.
- `#pragma inline` (gold u61 il.c, ext fifo.c fifo_get_free_size):
  - an inlined value on the right of + - & | ^: made first, kept in the
    next register, then the left, `OPW A, RWn` (no NEGW) (NOINLRFIRST);
  - the inlined parameter's copy in RW0 is no bar to the leaf move to
    RW4/RW5, as a parameter's stand-in (NOLEAFR4I);
  - from -O 3 and with -K, a caller's own plain parameter as the argument
    is read in place: the caller's other reads share its register
    (NOINLPDIR; `d->sz - qu(d)` reads d->sz through the same RW4). At
    -O 1 the original keeps a copy apart (k1, k2, k5 open).
  - inline_pragma now runs with the level set (it was 0 there).
  - the value kept for NOINLRFIRST is stored inside the inlined line, before
    the caller's `._LINE` again.
  - an inline candidate calling another inline function: inlined in turn
    also when the arguments went in directly (the repeat counted only
    copies made) (NOINLREPS; ext fifo.c fifo_push_*'s fifo_is_full).
  - an inlined value tested (`if (isf(d))`, `!isf(d)`, `?:`): the value made
    whole, a word narrowed to the byte returned read whole and ZEXT, then
    `NEGW A` for the flags (NOINLTEST; gold u61 nt.c t1-t5). Probe l79l.
  Probe l79k.
- A word member of a pointer parameter (never written) read twice or
  more in a run of plain statements storing only locals and calling
  nothing (the statement after the run too when its reads come first):
  read once into a temporary `.pm` (pmem2.rs, NOPMEM2; gold u62 mc.c m1,
  m5, ext fifo.c fifo_pull_uint8/16_nocheck). Set in place at the first
  read (`(t = d->m) >> 1`: MOVW A, @RW1+8 / MOVW RW4, A), or before the
  statement when that read is a right operand (`i & d->m`: MOVW RW4,
  @RW1+8 first). A named local set before it, beside a kept pointer, goes
  low (RW0), the temporary and later values in RW4/RW5 (NOPMLOW). Not
  beside a long local (l3: the original puts the long in RL3, open). Open:
  m2 (the pointer not kept), m3/m4 (declarations with initialisers).
  Probe l79m.
- A long parameter kept in a register (read three times) beside a word
  local: the long is given RL0 first, the local after it (RW2) (NOLPSFIRST;
  gold u64 lp.c p1, p2, ext dma.c DMA_change_BAP). Only for a parameter
  never written: `Dat = Dat << 4` keeps the old order (ext util.c PrHexD,
  learnt from the ext gate's LOST list). Probe l79n.
- `*p op= k` on a pointer parameter (near data, not volatile) counts as a
  read-modify-write for keeping p in a register, as `p->m op= k` did:
  two such and the pointer goes to RW0 (NOPRMWD; gold u65 rd.c r1, r3,
  r4, ext i2c_Func.c bit_in). Probe l79o.
- A parameter's stand-in read in a loop only as a table row
  (`T[b][i]`: `b * 64`), live across a call: not placed before a named
  local as NOPXNP does; the loop counter takes RW0, the parameter RW1
  (NOPXROW; gold u66 nv.c v6, ns.c n2, ext nmtMaster.c
  masterReadNodeState). Open: -O 4 n1 (the original never keeps the
  row offsets `b * 64` there and keeps b; at -O 1/-O 3 it keeps them and
  leaves b in the frame, as ours; dropping the offsets first on a miss
  (tried) made ext sdo.c SDOmGR much worse). Open: -O 1 n1/v4/v6 (a hoisted row
  offset and the counter in the other order), v5 (an unrolled loop: the
  original keeps the row offsets in RW5/RW4, the parameter in RW2).
  Probe l79p.
- WRONG CODE fixed (master too): a byte variable held in a register
  returned as a byte of the other sign (`signed char f() { unsigned char
  i; ... return i; }`) was returned without EXT. The original's callers
  use the whole word (gold u68 cx.c: `if (r9(3) < 0)` is CMPW on A after
  the call, `return r9(3)` as int is the word unchanged), so i = 200 came
  back as +200. Now extended as the function's type (EXT, or ZEXT the
  other way) (NORETRV; gold u68 rz.c z1, z2, z4, ry.c, ext tcp.c
  tcp_mapsocket). Probe l79q. Open there: y1 prints `MOVX A, #156` where
  the original has `#-100` (the same value), z4/y2 registers.
- From -O 1 an index with a constant added, `tab[i + c]`, is compiled as
  `*(&tab[i] + c)` (gold u69: mk.c k1-k6 and mj.c j1-j8 give the same code
  in pairs): the scaled constant taken out of the index. With an array
  symbol, `(tab + i * k) + c * k`: it goes into the symbol (`ADDW A,
  #_tab+200`), a displacement (`@RW1+200`) or a MOVEA (`@RW0+_tab+200`).
  With a pointer in a variable, `p + (i * k + c * k)` (`LSLW A / MOVN A, #4
  / ADDW A / ADDW A, @RW3+8`), and `&p[i] + c` is put in that order too
  (pmem2.rs index_plus: NOIXPLUS, NOIXPLUSP). Only for an element read or
  written, not an address taken as a value, `&tab[i + 1]`, which matched
  already (NOIXPLUSA; corpus af.c rds_decoder_init, learnt from the corpus
  gate); not with far data or a far array (corpus audio.c
  audio_set_fader); not when the same `(i + c) * k` appears twice in the
  function: the original keeps `i * 2 + 14` whole for both (NOIXPLUS2;
  corpus lcd.c lcd_send_seg_a). Unrolled (-O 3 up), `p + k1 + k2` is read
  as p displaced by both (NOSYMNEST; probes l78b v21, l78d m2, which the
  first version lost). Not at -O 0 (k1 there adds 1, then shifts). Byte
  arrays already matched. Long-standing (master too).
- A leaf's one temporary read at a displacement past -128..127 (only
  RW0-RW3 take a 16-bit one) is not moved to RW5 by NOLEAF1V: the counter
  stays in RW0 and the address in RW1, `MOVW @RW1+200, A` (NOLEAF1VD16;
  gold u69 md.c d1, d6; d5 at +120 still RW4/RW5).
- A negative constant put into a signed byte: into a register variable
  printed signed, `MOVX A, #-100`; into memory unsigned, `MOVX A, #255`,
  however it was written (`p->n = -1` too) (NOMOVXNEG; gold u69 mx.c m1,
  m3, u71 ff.c f2, f6 with -model LARGE; the first version, by the sign
  as written, lost corpus af.c rds_ps_collect in LARGE). Open in l79r:
  m5, j8/u3 (a second MOVEA reuses the dead index register), the
  unrolled word loops d3/d4/u2.
- A byte local set once to a constant and stored widened to a word, `i =
  -5; gx = i`: the word's constant, `MOVW _gx, #65531`, as `gx = -5`
  (NOLCWIDE; gold u70 ci.c e9, cp.c c2). Only on a store's right side: in
  a test the comparison of two constants was then left unfolded (corpus
  tuner.c tuner_band_next, 140 functions' labels moved). Open: c5 (to a
  byte, `MOV _gb, #156`). Probe l79s.
- -O 3, -O 4 and -K SPEED (the late loop levels; not -K SIZE): an endless
  loop gets no closing `._LINE` after its jump back, and an empty
  statement (`{};`, `;`) between an if's test and an endless loop right
  after it loses its line (NOINFNOLN, NOINFEMPTY; gold u73 il.c r1-r6,
  dl.c q1-q3, es.c e1-e6; ext udp_demo.c udp_demo_init, where
  `RESET_SYSTEM()` is `while(1)`). After another statement the `;` keeps
  its line (e3, e4). Open: r5, an endless loop inside another loop (both
  its lines before its label, and `NEGW A` as the outer loop's test after
  `MOVW RW0, A`), and r1's label numbering (the original uses one label
  more). Probe l79t.
- -O 1: a loop test that is a register word's load alone (`MOVW A, RW0 /
  BNE`) leaves A holding the variable for the body's first use, like a
  compare (NOKEEPABR; gold u74 ta.c a1-a4, tb.c b1-b8). Not at the late
  levels: there b6's loop takes another shape and the original reloads.
  Only where nothing later in the test changes A (NOKEEPSAFE): `p && n <
  12` puts n there, and the body used n as the pointer (wrong code on this
  branch from 8170149, public float 5a9b1cb included, until this; found by
  the whole-program gate; probe ka.c k1-k6).
- WRONG CODE fixed (master too): a word call's value put into a byte
  variable held in a register (`char a; a = f(); g = a;`) was stored
  whole, `MOVW RW0, A` with no ZEXT, and the register is read whole
  later, so g got f's high byte too and `while (a)` tested it (gold u74
  zc.c c1-c6, zd.c d3, d5: the original extends, EXT for signed char)
  (NORVCALLX). Open in zd.c: a parameter overwritten before any read is
  not loaded at all by the original, which then needs no LINK (d1-d6 at
  -O 1). Probe l79u.
- From -O 1 a parameter whose first access, in the body itself, is a
  plain store not reading it (`a = f(1);`, after other statements too) is
  not loaded on entry: its register is a new variable, and with nothing
  else in the frame there is no LINK (NOPDEAD; gold u75 dp.c p1-p3, p5,
  p6, dq.c s3, s4, s6, s7). Not when the store is in an if: s1 keeps the
  parameter in its frame slot, unpromoted (open). Open too: p4 and s8 (the
  original puts the global, or `&g`, in for the copy), p7 (a long
  parameter: stored back to its slot), p8 (a second register copy).
  Probe l79v.
- A written parameter whose entry value is used, stored once and read
  only once besides, is not promoted: it stays in its frame slot (`MOVW
  @RW3+6, A`), whether the store is in an if or not (NOPW1R; gold u77 cw.c
  w1, w3, w7; read twice, w2, w4, w6, it is promoted). Stored in both arms
  of an if/else whose test does not read it, it counts as dead on entry
  like a plain store (NOPDEADIF; w5: a new register variable, no entry
  load). Open: p4 and u79 cp.c c1, where the original reads the global
  again in place of the overwritten parameter (as it already does for a
  local, c2); putting the parameter through the locals' pass did not do
  it and made p5 and s4 worse (tried, dropped).
- -O 4 and -K SPEED (not -O 3): an empty-bodied while whose test reads
  nothing volatile, no bit field, and calls and sets nothing is made as
  at -O 1, `L: test / Bcc L`, without the guarding copy of the test before
  it (NOEMPTYINV; gold u78 ex.c k1, k5, k7, k8, ew.c m1-m4, ng.c n5;
  volatile k2, k4, k6 and the bit field k3 keep the guard, as does -O 3).
  Open: in m4 and n5 (inside another loop) the original uses one label
  where the outer loop's top and the inner loop's meet; k5 at -O 3.
  Probe l79w.
- With the library's functions known, a function defined as `strlen`
  is given the library's type: it returns an unsigned int whatever it is
  declared to return, so `return(-1)` is `MOVW A, #65535` and its symbol's
  type is 6, not 3 (NOSTRLENRET; ext system.c strlen, `INT16 strlen(...)`;
  gold u80 b1-b5: strcmp, abs, strspn and others unchanged). Known from
  -K LIB (at -O 1 too), -K SPEED, and -O 4 unless -K SIZE is given; -O 4
  -K NOLIB still has it. Probe l79x.
- From -O 1 a do loop whose body ends in a store to a local that the
  loop's test alone reads, as the first thing it evaluates, leaves the
  value in A for the test: the local gets no register (`._SYMBOL
  "result", V, 2, A, 0`), an earlier store to it goes, and a call's value
  tested against 0 is tested with `NEGW A` (NODWFWDA, dwfwd.rs; ext
  i2c_Func.c ACK_Poll, the MB90F591 copy now identical at -O 1; gold u81
  ap.c a1-a6: not with a continue in the body). Also explains l79t r5's
  `NEGW A`. Probe l79y.
- From -O 1 a long local set once to a constant, as a word one already
  was, has the constant put in its reads' place (`return e` with `e =
  0UL` before a switch of empty cases is `MOVN A, #0 / ZEXTW`, the local
  gone) (NOLCLONG; ext nsc_api.c NSCExecute; gold u82 sw.c s1-s5). Then
  arithmetic with it on another constant, or a cast of it, is folded
  (`e + 1` stored as `#74566`, `(int)e` as `MOVW _gi, #65535`; NOLCLFOLD,
  lk.c h2, h5), comparisons not; on the left of a commutative operation
  it goes to the right (`ADDL A, #5`; NOLCLSWAP, la.c g4). And a long's
  store is not kept for a constant carried past an if (the -O 1 rule for
  words; NOCROSSKL, sz.c t2, t3, t5). Open: lk.c h4, h6 (a long constant
  shifted), h7 at -O 4. Probe l79z.
- A long multiplied by 0x10000 is `ZEXTW / SWAPW`, as `<< 16` (NOMUL16SW;
  gold u83 sh.c q2, q7, qa). A word widened and shifted by 16 is extended
  once (`ZEXTW / SWAPW`, not `ZEXTW / ZEXTW / SWAPW`) at every level, not
  only -O 0 (NOSHL16ZZO; zz.c z1, z3, z5, z6); a signed word keeps `EXTW /
  ZEXTW`. A long or widened value in memory shifted or masked by a
  constant, beside a narrower value in memory widened, is computed first
  and kept in RL0, on either side of `+ | ^ &`, at every level (NOLOPFIRST1,
  -O 0 NOLOPFIRST0, right side NOLOPFIRSTR; ord.c o1-o8, ord2.c p1, p6-p8);
  as the left of a subtraction, the right then goes to RL2 (`MOVL A, RL0 /
  SUBL A, RL2`; NOLOPFIRSTS, p5). An add or subtract on the left was
  already right. Probe l80a.
- With -g from -O 1, an `if` or `switch` that does nothing takes the debug
  lines given since the last instruction with it: the symbols of locals
  declared there, the lines of their initializers and the `if`'s own line
  (a switch's lines up to it; its breaks' lines stay). At the function's
  start or just after a branch they are dropped; after an instruction
  they move to the block's end, before the next label or after the next
  branch, or before the function's closing line; just after a label
  something jumps to they stay (ext lifegrd.c proceedNMTerror; a label
  of ours nothing jumps to, as an if arm's, is passed over) (NOEMPTYHEAD,
  src/emptyhead.rs; gold u84 ve.c,
  vm.c, vw.c, vk.c; corpus tuner.c tuner_pi_search_check, an empty if
  starting an arm; ext nsc_api.c NSCExecute). A store the original drops
  only later (not a constant local_const takes) counts as an instruction
  (NOEHBAR; vk.c k1, k4 at -O 4: the symbol stays, only the if's line
  moves). Black-box reading: the original seems to drop the empty
  statement before its late dead-store pass. A plain nested block's own
  locals set once to a constant are put in place as the function's are
  (NOLCNEST; vm.c m4 at -O 1). Open: `switch (a) {}` with no cases (vw.c
  n3, and its -O 0 test), ve.c w5 (`e = a` copied into the return past an
  empty if), w6 (`return e + f` of two constants not folded).
- From -O 1 a parameter (address not taken, a word or less) copied into a
  local is put in the local's reads' place as a local's would be, past
  stores to memory and calls (NOPARAMCP; gold u85 cp.c c4, pc.c d2-d5,
  d9). An if doing nothing (pure test, empty arms) is passed over by that
  propagation, every known value kept (NOEMPTYIFAV; cp.c c1, c5 and
  l80b w5); at -O 1 a constant is still counted as carried past it, its
  store kept as past any if (vk.c k1, k4). A parameter copied into a
  temporary of ours (a ?:'s) is left (probes l78s, l78t, f04_condst b2).
  Open: pc.c d1, d7 (the parameter written after the copy: the copy takes
  the parameter's slot, the parameter a register), d6 and d8 at -O 4.
  Probe l80c.
- From -O 1 a word local set once to a constant (local_const): where it
  meets another constant in arithmetic the result is folded (`g = e + 1`
  with `e = 5` is `MOVN A, #6`), and a comparison too where it is a value
  (`return e == 5` is `MOVN A, #1`), not in a test (an if's, a loop's, a
  ?:'s, && ||), where `if (c & 0x80)` stays as written (NOLCWFOLD,
  NOLCWCMP; gold u86 wf.c f1-fa, l80d fd; corpus vol.c vol_audio_init).
  On the left of `+ & | ^` with a value it goes to the right, loaded by
  `MOVN A, #5 / ADDW A` after the value (not of `*` or `-`) (NOLCWSWAP;
  gold u86 ko.c, probe l80e). Open: l80d fb, fc, fe (a test made constant
  so: the original folds it, keeps the if's labels as an ordinary if's,
  drops the test's line as an empty if's, corpus vol.c vol_audio_init).
  A value's ?: whose test that folds is the live arm when that is a
  constant (`return e > 3 ? e + 1 : 0` is `MOVN A, #6`; NOLCWCOND), and
  the debug lines before its statement go as before an empty if
  (NOEHCOND; u86 l80d fe, probe l80f). Open there: the original's lines
  around the value (`._LINE 5 / MOVN A, #6 / ._LINE 5`: ours prints the
  ?: temporary's line and the return's both before it), and an
  assignment's ?: with a non-constant live arm (l80f fg). Probes l80d,
  l80e, l80f.
- From -O 1, `if (test) return ...;` (no else, nothing called or stored
  in the test, no && || ?: in it) whose test reads a pointer parameter's
  word member `p->m`, the same member read again in the plain statements
  after it (and a tail store, its address included): the member set into
  a temporary in the test, the later reads made from it (NOPMEMIF; gold
  u87 gc.c c1, c3, gd.c d2, d3, ff.c g2). Its register: RW4 with the
  pointer reloaded into RW5 when it is the only local (NOPMIF5); beside
  other locals a saved one, the scratch for the test's own temporary
  RW4 and not a local's register before it is set (NOUBPMIF), the
  local/pointer swap of NOPPLSWAP not made (NOPPLPMIF). Set as an
  operation's right operand: the left first, then `MOVW RW2, @RW0+8`
  straight into the register (NOPMSET). A register word on the left of
  `+` with a member through a pointer held in the frame on the right:
  the pointer loaded, then the left, the member the operand (NOPMRIGHT;
  u87 gh.c d2, e1, e2: a named local in RW4 so too). Learnt for plain
  globals: not kept (d1); a global struct's member is kept (d6), and a
  global pointer's (d7) too (NOPMIFG, and NOPMRIGHTG for the pointer),
  and into an else arm when the then arm leaves (NOPMIFE; d5). Open: a
  parameter compared (d8: the member in RW1, the parameter in RW5, A
  kept over the branch), `*p` itself (zz.c z2: kept in RW0, saved
  registers); with -g the original drops the dead last store to `w` in
  c1 and describes `w` as in the frame. ext fifo.c fifo_push_*: the test
  there an inlined value function (fifo_is_full), which this does not
  see into: open. Probes l80g, l80h.
- From -O 1 too, an if with an else whose then arm is a bare return: not
  a tail return (its jump to the exit, the exit's label numbered before
  the if's end), as at -O 0 (NOO1THRET; gold u87 ie.c y1, y5, zz.c z1:
  the exit's label one lower, a label more taken). Open (old, -O 0 -g):
  an else-if chain's last bare return given a `BRA` to the exit the
  original does not write (l80h y5). Probe l80h.
- Label counts of a loop tested by two (&& or ||), -O 3 and up, learnt
  from my own probes (gold u87 gv.c, gw.c, gx.c; ext uart.c getch, found
  when NOO1THRET moved putch's numbers): when the second test is a
  one-bit field's, the first pass counts the loop like any other (a label
  fewer, NOCHAINBIT) and the late pass takes no label more ahead of the
  top (NOLATEAND skipped); with a plain second test, the late bottom
  copy's spare is not numbered (NOLATEANDB). Open: `||` loops of bit
  tests still differ in code (gx r5, r6). Probe l80i.
- Learnt from ext bootloader.c (bisected with my own copies, gold u41):
  once a function containing an `__asm` statement has been compiled, the
  original marks the lines of later empty-bodied loops differently (-O 1
  and up: the empty statement gets no `._LINE`, and one label fewer is
  used); `#pragma asm` at file level does not do it. Open: only 2 of the
  25 misses in the two ext files that use `__asm` are this alone.
- Wrong code found and fixed (master too): at -O 4 and -K a long call
  result stored through an indexed far address (`h[i] = get0()`, h a
  frame array of pointers, compact and large) put only the address's
  low word in RW4 and stored with `MOVL @RW4, A`, so through DTB, not
  the stack's bank. The "call first, then the address" path now takes
  near addresses only (NOCALLFAR); far ones go the general way, `MOV
  ADB, A` / `MOVL ADB:@RW7, A` as at -O 1 (bug case
  far-member-call-store `_g`; the original drops the dead store there).
- Wrong code found and fixed (master too): a leaf's if/else whose arms
  each store through the same pointer (`if (k) p->n = ga; else p->n =
  gb;`, -O 1 up) had the arms' RW4 spans (t4m..t4n) made RW0, two spans
  being too many, while the store cross-jumped after the join kept RW4,
  never loaded. Cross-jumping now wraps the merged copy in a span marked
  as joining the ones it came from (`t4jN`), and the spans count as one:
  RW4 kept, as the original does (NOXJT4; gold u35 w.c w1, w2; l78t).
- -O 4, not -K SIZE: a `for` with an empty body whose counter, a local,
  is read nowhere else is dropped whole, with no line marker and no
  `._SYMBOL` for the counter: constant or parameter bounds, up or down,
  any step, byte, word or long (deadloop.rs, NODEADLOOP; ext Slugebn.c
  clok; gold u36 c.c, d.c; probe l78u). Only a loop known to end is
  dropped. Also the while form `i = c; while (i < n) i++;` (NODEADWHL),
  and a counter set again after the loop, in its block, before any read
  (NODEADSET). With a loop dropped, no local declared in its block gets
  a symbol, even one still used (NODEADSYMS; gold u36 j.c, k.c); the
  line markers with no code just before the loop go (back to the
  previous code), and a `for` right after it, unrolled whole, has no
  line for its init (deadloop's DEAD_MARK and NEXT_FOR, NODEADLN,
  NODEADNEXT; gold u36 m.c, n.c, j.c j2; probe l78v). Open: a global
  counter (d3: unrolled, `gi = 5` kept); l78v j6 at -O 3 (the while
  form, its loop kept: lines).
- -O 3, a loop with an empty body unrolled whole: the init's line alone,
  no copies, no step lines; each copy's labels still taken, and the one
  more after the last too unless it runs once (NOFULLUNREMP,
  NOFULLUNREMPB, NOFULLUNREMPT; gold u36 c.c c3-c5, e1.c-e5.c).
- Open (l78t t1, t2, t5, m5 at -O 1 and -O 3): a word ?: stored through
  a global pointer: the original reads the pointer into RW0 (RW4 with a
  displacement) before the test, the value left in A. Ours makes the
  `.lq` copy (NOCONDTMPP) but it is folded back into the global by
  codegen when the value has no temporary (with NOCONDTMPPW set it
  stays, in RW1); no switch finds the fold.
- Fuzz seed 1906 f4 at -K SIZE (master too, a different last bit), open:
  in an `if`'s else arm whose condition reads x1, a float local copy of a
  kept in its slot, `-((x1 * -536.109f) / (881.523f / a))` is made by the
  original as `-(x1 * ((-536.109f / 881.523f) * a))`, the constants
  folded; every simpler shape tried (u25 w1-w8, z1-z5) is made as
  written, as we do.
- Seed 1872 (fuzz, -O 1; master too): `x1 += -(k ? gs.d : (double)gu);`
  refused as `double temporary not planned`: the negated right operand
  was spilled whole, a slot the planner did not have. The original makes
  the ?: in its own temporary, pushes a, then the temporary with its sign
  flipped (`SWAPW`, `XORW A, #32768`), at -O 0 and -O 1 (r46 m6 g, i, j;
  NODNEGCQ; probe l78l n5-n7). The original fails on `x - (-(?:))`
  itself (create_rn_inf, as `gd[k & 3] -= -b`).
- Wrong code fixed (seed 1872 f5 at -O 0, newly reached once the file
  compiled; float only, master is right): `ps->d = c ? (-a) : -232.175;`
  with the pointer kept in its word at the frame's top stored the
  constant arm through RW0, loaded only in the first arm. RW0 is loaded
  from the word again after any label since its load (NOPINWLBL); the
  original loads it at the start of each arm (r46 n2; probe l78l n2).
- -O 0, a double ?: stored through the pointer word, an arm a double ?:
  itself: the inner ?: made in the ?:'s temporary (the frame's top,
  `LINK #10` with the word), then copied through the word by the block
  copy, as a variable arm is (NODARMQ; r46 n1, n3, n4; probe l78l n1-n4).
  -O 1 to -O 3, the pointer pinned in RW0: the same, the statement's line
  again at the join (NODARMQ1, NODARML; l78l n1, n3, n4 at -O 1, -O 3).
  Open: after `BEQ` on k, a nested `k > 1` reads k from A in the
  original; we load it again. Master does the same for ints (u27 r1, r4:
  also `LINK #2` for a nothing-used word); not float code, left alone.
- The original fails on `gd[k & 3] -= -b;` (k an int parameter, every level):
  `Internal Error at BE4@r_table.c@create_rn_inf()@443 /*The type is not
  exist process.*/` (a probe line, dropped from l78j).
- Loops unrolled whole (src/funroll.rs, NOFULLUNR; learnt from the
  original's output, probes l78a, l78b, l78d): at -O 3 and up, not
  -K SIZE, a `for` whose counter is an int, unsigned or long local, set
  to a constant, tested against a constant with `<`, `<=`, `>` or `>=`
  and stepped by a constant, running 1 to 5 times, is made one copy of
  the body per time round, the counter a constant in each (`g += 0` no
  code, `g += 1` INCW), its final value set after only if read later.
  Calls, ifs and locals in the body are fine. Not unrolled: a char
  counter, a body with a break, a body holding a loop (the inner loop
  is unrolled; the outer one judged before). Its line marks: the init's
  line, then each copy's lines and the body's last line, then the body's
  last line and the step's line once per time round; a copy left empty
  keeps its line. Run time SAME at -O 3, -O 4, -K SPEED and -K SIZE.
  A body whose continues are `if (c) continue;` among its statements is
  `if (!c) { the rest }` in each copy (NOFULLUNRCONT; v12, the original's
  code shape), and `v = a; while (v < k) { ...; v++; }` is taken as the
  for (NOFULLUNRWH; v18). In a loop holding another, the copies are not
  spliced into the outer body, and at -O 3 they get no line marks: the
  marks stop cse_block sharing `i * 2` over the copies, which the
  original does at -O 3 but not at -O 4 (v03), so there only the -g
  lines differ. At -O 4 adjacent constant steps across the copies merge
  (kmerge), the merged one in the last one's place, the others leaving
  their lines. Still open: label numbers in the copies (the original
  skips some, v02, v12); the invariant parts of the body worked out once
  at -O 3 (v05, l53 h10); which global's address is held at -O 4 (v05);
  a count above 5 (a6: partial, with the sums split over registers).
- Constant steps merged (src/kmerge.rs, NOKMERGE; probe l78c): at -O 4
  and -K SIZE, adjacent `g += k1; g += k2` (or -=, or `|=` twice) on the
  same plain variable, word or long, are one: `g += 1; g -= 3;` is
  `MOVN A, #2; SUBW _g, A`. Not an array element (w6), not with a
  statement between (w2) or a variable operand (w7). Together with the
  unrolling: `for (i = 0; i < 4; i++) g += i;` is `MOVN A, #6; ADDW _g, A`.
- -O 4 (and -K SIZE, -K SPEED), a call's value stored through a pointer
  (gold probe c04_pcall, learnt from the original's output): `*pi = h(k)`
  with pi a variable is the value, then `MOVW A, _pi` and `MOVW @AL, AH`,
  not the call-first form through RW0 and RW4 (NOCFPLAIN); `pi[k] = h(k)`
  keeps the value in RW0 and the address in RW1, the next register up,
  not RW4 (NOCFNEXT), but only with no local in RW0 or RW1 (ext i2c
  HighDensSequentialRead at -K SIZE: i in RW0, the value in RW1, the
  address in RW4; the first form of this rule lost it in the ext gate). c04 q, r, s, v and s09 g4 now match; run time SAME.
- Wrong code (our own; fuzz seed 1523 f0 at -O 1 and up): a constant
  `if` whose dead arm holds a ?: needing a frame temporary. The plan gives
  that temporary no room (size 0, fprop::dead_arm_temps, as the original
  does), but the arm was never generated, so `temp_next` stayed on it and
  each later ?: took the slot before its own: a double ?: at -12 and a
  float ?: after it also at -12, over the double still to be read. Now
  the constant-if path steps past the dead arm's size-0 entries where the
  arm would be (NOLITDEADT; probe l77q q2 frame and run time; seen run
  against the original in the emulator: SAME). Learnt from the original's
  output: it still spends label numbers on the dead arm (q2's labels run
  6 higher; LITDEADF reproduces them but also leaks the arm's frame and
  registers), and it folds `x ? :` after a constant store to x in the
  same block (q1, q3): both open.
- Wrong code (our own, from NOFNEGRL3; fuzz seed 1482 f2 at -O 4, a loop
  counter in RW0): `gu = (-(float)gc) * (float)gdd`, the float negated in
  RL3 (`MOVL RL3, A; MOVW A, #32768; XORW RW7, A; ...; MOVL A, RL3`). The
  finaliser took RW7's word for another value, found no pair for RL3,
  and moved it to RL0 with RW0/RW1 saved about it, leaving the XORW on
  RW7: the sign never flipped. Those lines are now kept as they are, as
  RL2's were (NOFNEGFIX), and RW6/RW7 held to the read back (NOFNEGFIX3;
  probe l77p). Only RL3's own four lines are kept: keeping every line to
  the read back was wrong code too (fuzz seed 1580 f5 at -O 4,
  `(-a) - (pf[1] * a)`: the product's RL2, renamed RL0 elsewhere, was
  read as RL2 inside the kept lines).
- Wrong result against the original (one bit of a double, fuzz seed 1467
  f5 at -O 4, older than these rules): `(32.67 / x0) * (((float)gs.i *
  (double)gl) * b)`. With a constant among the plain terms and all the
  worked-out leaves multiplying, they are applied in the order made, not
  reversed (NOFRTREEHRK; probe l77m h1, h13; one dividing: reversed as
  before, l37_fold u9). A local double set from a worked-out value (`x0`)
  is neither copied to a slot nor applied first: applied last, after the
  operations (NOFRVARLEAF; probe l77n g1, g5, g6, own code in the
  seed's shape). Debug switch DBGFR prints each chain before and after.
Left in l65: q79 (the same conversion added then subtracted, one slot:
the original applies them in source order), q12 (the original factors
`a * c + d * a` as `(c + d) * a`), and the deeper orders of q3, q8, q19,
q21, q25, q33, q42, q49, q56, q58, q64, q66, q72.

Not done: reordering through a compound assignment (`gs.d /= C / T` is
`gs.d * (T / C)`), and chains mixing worked-out leaves with a constant
three deep (probe l37_fold u1, u3, u6, u9, l38 c9). These change results.

### Negated left operands (fuzz seeds 623, 659: internal errors)

- Single: `(-a) op y`, a plain, y calling a helper: y first, kept in RL0;
  then a loaded into RL3 and its sign flipped there (`XORW RW7`); the
  helper with RL2 = y. Before, ours held -a in RL0 and failed on a pointer
  in RW0 (`(-a) - (ps->f - a)`). Probe l29_negl, all levels. NOFNEGL3.
- Double: `(-x) op y`, y calling a helper: -x first copied to a slot.
  For a named variable, the sign byte goes first and the other seven bytes
  are moved after it, as for `d = -x`. For a member or `*p`, MOVSI copies
  eight bytes and then `XOR @RW0+7`. Probe l30_negd v1-v9, w1-w5.
  NODNEGSNAP.

### An integer operation over a double compare (fuzz seed 697)

`gi = (!gff) ^ (gd[k] > a)`: the compare copies gd[k] to a slot with
MOVSI, which counts in RW0, so the left value is held in RW1, the same
rule as for a struct copy (NOSNAPCOPY). At -O 0 the copy's address goes
in RW0 all the same; optimized, it goes in RW4, with RW0 saved around the
copy (NOCPORW4). Before, this was an internal error. Probe l31_xcmp.

### A converted float on the left, a pointer read on the right (fuzz seed 773)

`(float)gi - (*pf - x1)`: the left is converted first and kept in RL0,
and the pointer goes to RW7. Only RW7 is then taken, so the right
operand's sign flip still uses RL2 (NOFPTR7T). Before, this was an
internal error at every level. Probe l40_cvl.

### Far data: a float operation's bank at the statement's start

`gff - a` in LARGE: the bank for gff is loaded at the statement's start,
before -a is worked out in RL0, when nothing but frame reads and sign
flips come before it (NOBNKHINT0; probe l33_bnk).

### Known remaining differences (not yet matched)

- The rule above for x reached through a pointer (`*pf op= ...`,
  `ps->f op= ...`, `gf[k] op= ...`): at -O 0 the original keeps the
  address in a word temporary as well; not done.
- Far data: the bank for `q[i]` set before the index where A is free (the
  original's order) is done only beside a call; elsewhere the index is
  kept in RL0 over the bank load (correct, a different order).
- `pl[k] = ql[k] + fl(k)`: internal error (see above).
- A LARGE runtime fuzz needs a startup that copies INIT_prog through
  DTRANS; ours copies the medium model's sections only.

### Conversions folded at -O 1 and up (NOFCVT2)

From -O 1 the original converts an exact pair once: `(float)(double)gl` is
one LTOF, `(double)(float)gi` one ITOD, `(float)(double)fa` is fa itself.
At -O 0 both conversions are made. Exact means a float made a double, or
an integer of a word or less (or a long, going to a double) made a
float or double (probes l48 c1-c9, run at each level).

### A double argument copied while RW0 holds a pointer (NORW0CPY)

From -O 1, an argument list in which a later double argument is copied
from memory (not a local, not a constant) while RW0 is held for the call's
earlier arguments: the copy is made through the block copy's own RW0 use,
not by reading RW0 "again" (fuzz seed 814 at -O 1 and up, an internal
error "RW1 written while it holds a pointer"; probe l49). At -O 0 the old
path stays (it gave `MOVW RW8, A` there).

### Conversions on the right worked out first (src/fhoist.rs)

`L op R`, op one of `+ - & | ^` on words or longs, with R holding
float-to-integer conversions (FTOI, DTOI, ...) and L worked out with no
helper: the original makes R's conversions first, each into the next
register (RW0, then RW1), then L, kept in the next register (RW1 past
one conversion, RW4 past two; a long in RL2), then R reading the
registers, then the operation. `(gi ^ k) | ((int)a ^ (int)b)` is FTOI,
`MOVW RW0, A`, DTOI, `MOVW RW1, A`, then gi ^ k into RW4, then `MOVW A,
RW0`, `XORW A, RW1`, `ORW A, RW4`. Found by running seven such shapes
through the original at -O 0, -O 1 and -K SPEED (probe l53; fuzz seed
967, where our left long in RL2 was overwritten by the second helper: an
internal error). Switch: NOFCONVHOIST. Not with register variables
(-O 1 and up in a function that has them): the original then mixes
registers, frame temporaries and kept values (seed 967's f2 at -K SPEED),
not matched; there a word left is kept in RW7 (then RW6) across the
helpers, which keep both (NOFHRW7), so the code is right if not the
same.

## Runtime helpers

`asm/lib/rtlfp.asm` (entry stubs) and `asm/lib/rtlfpc.c` (arithmetic,
compiled by our fcc907 into `rtlfpc.asm` with `asm/tools/mkrtlfp.sh`):
every helper the compiler calls, single and double. Their rules (rounding,
the original's departures from IEEE 754, NaNs, conversions, condition
codes, registers) are in `asm/NOTES.md`, each learnt by running
lib905m.lib as a black box in an emulator. Differential result: the same
drivers linked with ours and with lib905m.lib give identical output on all
18 data sets (about 21,000 cases) and identical condition codes on 3,248
comparisons and tests. There is no FSUB or FSUBL in lib905m.lib, and none
in ours.

Registers the helpers change (run: lib905m.lib in the emulator, each
helper called from inline assembly with RW0-RW7 holding markers, probe
`hr` of the fuzz work): every float helper changes RW4 and RW5 (FTOI only
RW4 on the case run) except FTEST, which changes neither; none changes
RW0-RW2, RW6 or RW7. So nothing may be held in RL2 across a float helper,
and the compiler's register passes must count RW4/RW5 as taken at each
such call (NOCALL45).

The carry each helper leaves matters: FCMPL (and FCMP) with both operands
zero leave Z set and C as it came, so a compare of two zeros after a
helper takes that helper's carry (fuzz seed 965 at -K SPEED: FMUL, FTOD of
0.0, then FCMPL; `>=` came out true with ours, false with the original's).
The rules, learnt by calling each helper with CCR 00H and 1FH on entry
and writing out PS (tools/rtlfp/gen_hflags.py, six random operand sets;
sweeps over every exponent for FTOI and FTOL; probes at FDIV's underflow
edge), are in asm/NOTES.md. They now hold for every case run (4,428 calls)
but FTOI and FTOL of a float of 2^33 or more (an overflow, undefined in
C), whose carry follows no rule found.

## 3. Bugs of the original (matched or avoided)

- `x = -fd()` (fd returning double) and `x = y - -z` stop the original with
  `Internal Error at BE4@r_table.c@create_rn_inf()@443`. (run: d06_order)
  This holds for doubles only, at -O 0, -O 1 and -O 4 alike: `(gdd + a) - (-b)`
  fails, and `(gf + a) - (-a)` on floats compiles (run: wc ob, ob2-ob4).
- `(a - a) * (-a)` (a float, as a float or a double, assigned or
  compounded) makes the original hang at -O 1 and up: ccoms.exe never
  finishes (killed after 45 s; -O 0 compiles at once). Run: wc h2-h4,
  l37 u5 (dropped from the probe for this reason). Ours compiles it.
  So does `a - (k ? -gd[0] : x)` at -O 1 when k is a constant that is
  true (`2.0f && 105.0`): the `?:` folds to `a - -gd[0]`. (run: fuzz seed
  278 at -O 1; ours compiles it)

## 4. Fixes outside floats found on the way

- Struct copy with both addresses computed (`sa[i] = pe->d`) lost the
  destination address (wrong code). The original keeps the computed
  addresses in registers. (run: t04_struct)
- `i = !l` for a long compared only one word (wrong code); the original
  uses `CMPL A, #0`. (run: s05_lnot)
- A long zero argument is pushed as one word twice. (run: d10_cpush)
- An empty statement `;` has a `._LINE` of its own (an empty `{}` none), at
  every level: `DEBUGOUT(c)` defined as `; {};` gives three. (run: g04_empty)
- `T_void f(T_void)`, a typedef name for void alone, declares no
  parameters. (run: g01_quals)
- A const volatile object's debug type is `._TYPED C` then `._TYPED V`.
  (run: g01_quals)
- A volatile object read for nothing: a word into RW0 (RW4 when optimized),
  a long or float through A into RL0, a byte into A; a word through a
  pointer: pointer and value both in RW0. (run: g02_vread)
- String literals in a call's arguments are numbered left to right (they
  are pushed right to left). (run: g03_strs)
- At -O 1 and up a block copy with a computed address puts each computed
  address in a register (RW1, then RW4), saves RW0, loads both addresses
  and copies. (run: t04_struct, d01_move)
- A function returning a struct (or a double) has no LINK when it needs no
  frame, at -O 1 and up. (run: t01_struct g4, d03_ret)
- At -O 1 and up, RW0 is saved around every block copy
  (`MOVW A, RW0; PUSHW A ... POPW A; MOVW RW0, A`). (run: t02_struct,
  t03_struct)

- Wrong code: a long temporary placed in RL2 while a MULUL call inside its
  span overwrites RL2 (`m = ((u32)ah * bh << 16) + mid + (ll >> 16)` with
  u16 locals in RW0-RW2, -O 1). The original takes RL3. Fixed: a pair the
  code writes inside the span is not chosen (NOLCLOB). (run: wc2)
- Wrong code: RL2 set for MULUL (`MOVL RL2, A`), then a scratch word for an
  array index placed in RW4 before the call (`(u32)x[i] * y[j]` with local
  arrays and RW0 holding a local, -O 1). Fixed: RL2 counts as held from its
  setting to the helper call that reads it (NORL2CALL). (run: wm3)
- Wrong code: a long temporary that takes over a local's register pair
  saved the pair inside one conditional block and restored it in another;
  a path skipping the first restored a value never saved (the local `s` in
  rtlfp_fdivl). Fixed: the save and restore go round each setting when the
  whole extent is not entered only at its start and left only at its end
  (NOLSPCLOSED). (run: rtlfpc.c)
- Internal error ("MOV R0, #11 overwrites a pending RW4/RW5") for
  `m->h = ((x->h & M) | K) << 11 | (x->l >> 21)` with members through
  pointers: the right operand is kept in RL2 and the left's shift count
  goes through R0. The original keeps the left in RL3 and makes the right
  second. Not fixed here. (run: ie1)
- Internal error ("MOVL RL0, A overwrites a held register") for rtlfpc.c at
  -O 0. Not fixed here.
- A declaration after a statement (C99) is accepted; the original stops
  with E4062C. Not fixed here.

Found by the float fuzzer at -O 1 (`tools/fuzz/fpfuzz.py -O "-O 1"`), all
in master's register passes, all wrong code, all fixed here:
- A load into A folded into a register load before `CALLP ITOF` (any
  helper), as if the call overwrote A: the helper read garbage (NOHELPA).
- A float helper's RL2 operand renamed to RL3 by the long temporaries'
  allocation (NOFRL2FIX); a float negated in RL2 renamed but not its
  `XORW RW5, A` (NOFNEGFIX).
- A temporary living across an RW0-saved block copy renamed outside the
  copy and not inside it (NOMOVSFIXW); the save not recognised when the
  parameter's load before it had been folded away, so the copy's count
  went to RW1 (NOPUSHRW0X).
- RW0's restore after a block copy taken for a scratch word and moved to
  RW7 over a helper call (NOHX7POP).
- A value held in a register pair moved to RL2 across a helper or function
  call, which changes RW4/RW5 (NOCALL45, from the measurement above).
- `gf[i] = f(k)` with f returning int stored the int extended, with no
  ITOF; a long call's value stored to a float element unconverted
  (NOCALLIXF). In master too.
- -O 1 and up: `x * 0.0` (x free of effects) is +0.0 in the original, x not
  read (a double in memory still copied to a frame temporary); computing
  it gave -0.0 for negative x (NOZMUL; gold probe o03_alg).

## -O 1 single precision (runs)

- A float or double local left in the frame is named in the debug
  information as in register RW0 (`._SYMBOL "t", V, 11, R, "RW0"`), with no
  RW0 save; one removed by copy propagation is `A, 0`. (s06_floc f1, f12;
  d05_mem f9)
- `*p op= x` on a float through a global pointer `p`: `p` is loaded again
  after the helper call, before the store. (s06_floc f6, f14; i01_cmpd f5)
- A discarded volatile read goes to RW4 only in a leaf function; with a
  call in the function, RW0 (saved). (g01_quals)
- Float arguments: the arguments up to the last one that calls a helper
  or a function are evaluated first (a float into RL0, an int call result
  into RW4), then all pushed right to left. (s07_fcall f4)

## -O 1 doubles and block copies (runs)

All learnt by running the original on the probes named.
- `x = arr[i]`, `arr[i] = x` for doubles: the element's address made into a
  register of its own first, RW0 saved after it, then the copy (the struct
  case keeps the symbol-plus-offset form). (d01_move f8, f9)
- `sa[i].d`: the member's displacement added to the symbol
  (`ADDW A, #_sa+2`), then `@RW0` and `@RW0+4`. (d05_mem f10)
- A struct-returning call's value copied: the call first, then RW0 saved.
  (t01_struct)
- A function whose only calls are block copies is not a leaf for register
  order. A local set and read once that lives across a copy, in a function
  with no branch, avoids RW0 (RW1 then RW4). Read more, or with a branch
  anywhere in the function: RW0. (t05_leaf, t07_blk, t08_blk; two ties
  among such locals, g6 and h6, still differ)
- A copy just after a loop head: A holds RW0 only when the loop's test
  compares RW0's variable with something not a constant; a head that a
  forward branch reaches: A is unknown. (t03_struct, t05_leaf, d12_copy,
  d04_expr f13)
- In a function making no call, a scratch pointer goes in RW4 (no save),
  not RW0: `pw->f = gi` is `MOVW RW4, _pw`. With a call: RW0. Integers too.
  (i04_pst, d13_pstore)
- A float global used often has its address kept in a register (RW0) as an
  integer one does; a float negated while RW0 or RW1 holds a variable goes
  through RL2 (`XORW RW5, A`), otherwise RL0. (d04_expr f16, f17)
- `x = c ? y : z` on doubles: a `._LINE` at the start of each arm, and the
  copies' common tail merged after the join. (d04_expr f13)
- `y = x++` on doubles: the old value copied to a temporary, the sum made
  from x itself. (d04_expr f18)
- `L = e; ... L ...` with L a double at a fixed address (a member of a
  global, or reached through a local or parameter pointer) and e computed:
  e kept in a frame temporary, copied to L, and the next statement reads
  the temporary (a sum's left operand). Through a global pointer, into a
  plain variable, past another store, or with e a constant: no. With e a
  variable: the next statement reads the variable. (d14_fwd, d05_mem f11)
- A store to a double local or parameter that nothing later reads is
  dropped, its line kept, in a function without loops. (d12_copy f5)

## 3a. A miscompilation by the original, matched

- At -O 1 and up the value of `a || a` and of `a && a` (one object read
  twice) is taken as 1 whatever `a` holds: `i = j || j;` stores 1, and
  `i = i && x; ... i = i || i;` drops the first statement. As a branch's
  test it is made rightly, as a test of `a` alone. The labels the dropped
  code would have taken are still used. Matched (NOLVSAME). (i08_oror,
  d08_temps f4)

## -O 1 differences found outside floats (not fixed here)

- `k - x` with x a char or int and k a constant 0 or 1 (also `!5 - gc`,
  `!(-88.0646f) - gc`): the original makes `MOVN A, #k; MOV A, _gc; SUBW
  A`, or `MOVW A, _gi; NEGW A` for an int; ours `MOV A, _gc; MOVN A, #0;
  SUBW A; NEGW A` and `MOVN A, #0; SUBW A, _gi` (probe l74n n1-n5, all
  levels; fuzz seed 1026 f0). Correct, a different form.
- An `if (0)` arm (or `if (1)`'s else) takes the labels it would take if
  generated: 2 for an if, 3 for an if-else or ?:, 2 for && or ||, 5 for a
  while; ours none, so later labels run low (probe l74w, ints alone too:
  `if (0) { gi = gi ? 1 : 2; }` gives L_30, ours L_27). Master's LITDEAD
  and LITDEADF fix the plain cases, but which labels come ahead of the
  live arm depends on its shape (an else holding an if: 1 ahead with the
  dead arm first, 3 with it last).
- A ?: stored through a pointer variable, `ps->x = gi ? a : b` (probes
  l74g, l74h): the original reads the pointer once, before the test. For
  a long or float (h1, h2): -O 0 keeps it in a word at -2 (`LINK #2`) and
  in each arm loads RW0 from it and stores; -O 1 loads RW4 first and
  stores once at the join (ours the same); -O 4 loads RW4 in each arm. An
  int (h3), -O 1: `MOVW RW0, _ps` first, the store `MOVW @RW0, A` at the
  join, and an arm whose value is the test's `gi` takes it from A; ours
  goes through RW4 and `MOVW @AL, AH`. A double: see the float rules above. With -g, -O 1 (h1,
  h2): the join's `._LINE` before the store; ours after.
- With -g, an `if` under a test known false: one `._LINE` more than the
  original after the else arm (probe l74o o1-o5, ints alone too), and an
  int local read only in the dead arm keeps its symbol (l74n n8).

- Master (after the merge of 5aadb28): `*pl = *pl * g` with long `*pl`
  at -O 0 no longer reloads RW0 from `_pl` after `CALLP MULL`, as the
  original does (probe i01_cmpd f2). The emulator gives the same result
  (MULL leaves RW0), so it is a byte difference, not wrong code.

- An `if` whose arms hold only dead stores to an int local is not
  dropped: ours makes its test and branch (probe l71r r3: `int x0 = b * 3;
  if (k) x0 = b;` at -O 1 and -O 4; the original makes nothing of it).
- A global's store overwritten after a loop with no call in it: dropped by
  the original inside the loop (probe l71t t1: `while (k--) if (gi) gj =
  2; gj = 3;` leaves an empty loop); ours keeps it.
- -O 4: loops that do nothing are deleted by the original (probes l73y,
  l73y2: `while (k--) ;` leaves one `DECW @RW3+6`); ours
  keeps them.

Found with the probes t05_leaf, t06_loop, i05_lv, i06_lv, i07_wdec (in
master too):
- A constant-bound `for` loop at -O 1: one `._LINE` fewer than the original
  before the test, and one fewer after it. (t06_loop)
- `i = j && k` (a logical value) at -O 1: the original keeps the value in
  a register local (RW4, RW5 in a leaf), set to 0 then to 1, and forwards
  it into the next statement's read of `i`; ours uses the -O 0 frame
  temporary. (i05_lv, i06_lv)
- `while (i--)` on a global at -O 3: the original keeps `&i` in RW0.
  (i07_wdec)
- At -O 0, `for (...) g += i; sx = sy;`: a `._LINE` after the closing copy
  is missing. (t05_leaf f2)
- A double global set to a constant is propagated into the next
  statement (`y = 1.0; x = *p + y;` pushes 1.0). (d14_fwd f6)



Probes i01_cmpd, i02_cond, i03_idx; integers only:
- `*p op= x` through a global pointer with a helper operation: the
  original loads `p` again after the call (`*pl /= g`, `ps->l *= g`); with a
  helper on the right (`*pl += g * 3`) the right side comes first, into
  RL0, then the pointer into RW4.
- `x = c ? x : y` becomes `if (!c) x = y`.
- `return c ? a : b;`: a `._LINE` after the join label.
- `a[i] = a[i+1] op x`: the scaled index is computed once into RW0, the
  two addresses as `MOVEA RW1, @RW0+_a+4` and `MOVEA RW0, @RW0+_a`.

## Rules found by fuzzing at -O 4, -K SIZE, -K SPEED (seeds 400-699)

Each learnt from the original's output on the generated program, then on
a reduced probe (named):
- `*p op= y` / `p->m op= y` on floats, p a near pointer variable, y over
  one ?:: x read through the pointer and copied to a frame temporary
  before y. At -O 1 to -O 3 the pointer stays in RW0 and RW1; at -O 4,
  -K SIZE and -K SPEED it is loaded into RW0 again before the store
  (NOFQPTR, NOFQPTR4; o44_pfq2 w1-w3).
- An assignment whose value involves a float or a double (other than a
  float constant) blocks global dead-store elimination: the original
  keeps `i = j + 1; <float statement>; i = 1;` (NOGDSEFL; l28_gdse).
- `x * 0.0` with a ?: in x: x worked out all the same, the result +0.0
  (NOZCOMPQ; fuzz seed 440, where ours gave -0.0).
- At -O 1, a ?:'s value reaching `MOVL RL0, A` at a join is stored there
  too (NOLCSEJOIN0).
- Optimized, a float ?: of floats stored through an address goes as a
  long one does (master's NOCONDLA): each arm's value left in A, no frame
  temporary (NOCONDLAF; probe l74h h1 at -O 1). At -O 0 and -O 4 the
  original differs from ours for both, see the master differences.
- A double ?: stored through a plain near pointer variable (`ps->d = gi ?
  b : gd[1]`) has no ?: temporary at -O 1 and up. At -O 1 to -O 3 (not
  the -K levels) the pointer goes to RW0 before the test, each arm storing
  through it (`MOVW A, RW0; MOVN A, #6; ADDW A` for a copy's address, RW0
  saved about its MOVSI); a read of the same lvalue in an arm loads the
  pointer afresh into RW1. At -O 4 and the -K levels it is read in each
  arm (NODCONDPIN, NODCPINX; probes l74g g1-g6, g8, l74h h4, h5; fuzz seed
  1028 f4). Not matched: an indexed target, `gd[gi] = ...` (g7, h6: the
  index scaled into RW0 first, then `MOVEA A, @RW0+_gd`). At -O 0 the
  pointer is kept in a word at -2 (`LINK #2`, `MOVW A, _ps; MOVW
  @RW3+-2, A` before the test), each arm addressing through it (`MOVW A,
  @RW3+-2; MOVN A, #6; ADDW A`) with no RW0 save (NODCONDPIN0; the
  same probes).
- -O 0, a float ?: of floats stored through a plain near pointer
  variable: as a double's, the pointer kept in a word at -2, each arm then
  stored as `*p = v` with p a local at -2 (value or pointer first as
  there; RW1 for a read of the same lvalue) (NOFCONDPIN; probes l74i
  i1-i4, l74h h1; f04_condst a5, b5).
- -O 1 to -O 3, the same with an arm calling a helper: the pointer still
  first, in RW0, kept over the arms (`ps` read through RW1), not the
  value first as for a plain helper value (NOFCONDADDR; probe l74i i3).
- Optimized, a function making no call: RW1 goes to RW5 along with RW0 to
  RW4 when it is used as RW0 may be (NOLEAFR5; probe l74i i4 at -O 1:
  `MOVW RW5, _ps; MOVL A, @RW5+2`).
- `(c ? x : y) + b` (or `*`), a double ?: on the left and b worked out (a
  conversion, an operation): the ?: made into its temporary first, then b
  pushed, then the temporary; ours made b first (NODCONDLF; probe l74j
  j1-j3, j7, all levels; fuzz seed 1025 f5; fixes l34 t4).
- -O 1 and up: an operation made constant by `x - x` folding to 0.0 is
  folded as a written constant one: `(b - b) / (-119.0)` on doubles is
  +0.0, as the original folds `0.0 / (-119.0)` (its sign wrong, matched);
  on floats `(a - a) / -2.0f` is -0.0 (NOXMXFOLD; probe l74z t1, y6; fuzz
  seed 1056 f0, whose run printed -0.0 against the original's +0.0).
- -O 1 and up: a word integer made a float or a double and then a byte
  (`gc = (float)k`, `guc = (double)k`) is the integer narrowed, no
  ITOF/FTOI: exact as the wider round trips are (NOFRTRIPN; probe l74r
  r1, r2, r5, r6; fuzz seed 1056 f2).
- An unsigned byte made from a float or a double and widened to a long
  (`return (unsigned char)b;` in a long function) goes as an int widened:
  `DTOI; ZEXT; EXTW`, not ZEXTW, at every level (NOFUCHL; probe l74r r7,
  r9, r10; fuzz seed 1064 f1).
- -O 4 and the -K levels: a float made by a call (its value, or converted
  from it) stored through a global pointer: the call first, then the
  pointer in RW0 (`ps->f = f2(...)`; -O 1 to 3 load the pointer first)
  (NOFCALLVAL; probe l74c c1, c2, c5; fuzz seed 1065 f3; suite l47 t1-t4,
  l49 t1, o27_parg p1 fixed at -O 4 and both -K levels).
- -O 1 and up: a variable just stored and then converted by a helper
  (ITOD, UITOD, ITOF, UITOF, LTOD, ULTOD, LTOF, ULTOF) is read again from
  memory before the call (word, long or byte, at a symbol), not taken
  from A as for integer use (NORLCONV; probe l74e2; fuzz seed 1043 f0).
- -O 1 and up: a float local made a copy of another float (or of a
  constant) is carried into its reads as a double's copy is (dcopy_prop),
  its store and frame room gone: `float x1 = a; gf = x1;` stores `a`
  directly, `LINK #0` (NOSCOPY; probe l74w2, l74x v1-v6; fuzz seed 1049
  f0). A copy's range runs on past another local's declaration that
  neither reads it nor changes its source, and into a `return`, for
  doubles too (NOCOPYDR; l74x x1-x5). Still different: a copy read by
  another local's declaration (`float z = y;`, x6).
- -O 1 and up: a float local never read as written, stored a value made
  by one call (converted, or with pure arithmetic round it): the call
  alone, as a statement, the conversion and arithmetic and the store gone
  (`x0 = fl();` into a float is `CALLP _fl`, no LTOF) (NOFDSECALL; probe
  l74z2 z1, z2, z5, z7, z8; fuzz seed 1101 f2). In `-g` such a local is
  named `R, "RW0"` when the value was the call's own, unconverted (gold
  probe l71v v4, v6, l70z z4), `A, 0` otherwise. A local that vanishes
  (see vanishing) may have such a store outside an `if`'s arm: it is kept
  as its call (NOFVANCALL; l74z2 z6).
- -O 1 and up: copies are carried partially: a local stored a copy and
  stored again otherwise has the copy's reads up to its next change (or
  its source's) read from the source; the copy's store is dropped when
  that change is a plain store not reading the local, or a return ends
  the reach, and kept otherwise (a store in an `if` after it) (NOPARTCOPY;
  probe l74p p1-p5, l74z2 z4).
- Wrong code fixed (found by run-time fuzz, seed 1153 at -O 1, there
  since the first zero-product rule): a negated zero product,
  `-((double)k * (b - b))` or `-(a * 0.0f)`, is +0.0 in the original, its
  operand worked out as for x * 0.0 (the same code as without the minus);
  we negated the zero and stored -0.0. Negated twice, `-(-(b * 0.0))`, the
  original negates at run time (the sign byte flipped in a frame copy),
  -0.0; we now give -0.0 too, by another sequence (NOZMULNG; probe l74m;
  nn6 still differs in form).
- -O 1 to 3: a double just popped and pushed again is not copied back
  with MOVSI (the d_keep snapshot) while RW0 holds a store's address: we
  refused `*pd = f0(-129.052f, a, (int)(b - a));` with an internal error
  (`MOVW RW0, #8 overwrites a held register`; pre-existing; fuzz seed 1152
  f4). Now pushed again (NOSNAPRW0; probe l74g2 g1). g1 still differs in
  form: we copy `(double)a` to a second temporary for `b - a`, the
  original reads its one temporary for both.
- -O 1 and up: a global stored and stored again before anything could
  read it loses its first store (opt's global_dse) in more cases: a float
  or double global too (NOGDSEFG; probe l74d d5); the second store's own
  value converted from a float no read of it (`gc = 5; gc = gf[3];`, its
  FTOI no call), though float arithmetic there still is (`d = (b * c) +
  (double)gi;` three times keeps every store, gold probe l26_slots)
  (NOGDSEFOWN; l74d d2-d4; fuzz seed 1129 f1); and an element of a global
  array read at its symbol plus an index reads that array only, not every
  global (`gc = 5; gc = gia[3];` and `gia[gi]` drop the first store, `*pi`
  keeps it) (NOGDSEARR; l74e3 e1-e3). The last is integer code too.
- Wrong code fixed (found by run-time fuzz, seed 1175 at -O 4: the
  program hung; there since 3adab9a): two ways the double temporary
  planner and the code generation parted. (1) The test of a double ?:
  made into its temporary was generated as a store to a double (SNAPOK),
  so an element left of a converted right was copied first (MOVSI), which
  the planner had not planned; the original reads it in place, so now do
  we (NOSNAPQT; probe l74q y1, which we refused before as an unplanned
  temporary). (2) The planner planned an `if` arm under a constant test,
  which the code generation leaves out (NOLITIF); its slots raised the
  ones later code chose, and one planned slot was given no place: offset
  0, `@RW3+0`, over the saved frame link. The planner now plans the live
  arm only (NODTLIT; l74q w2). A temporary with no place is now refused
  as an internal error, never emitted (NODSLOT0).
- -O 1 and up: a float stored then converted by a helper (FTOI, FTOUI,
  FTOL, FTOUL, FTOD) is read again first, frame slot or symbol
  (NORLFCONV; probe l74r2 q1-q4, q7; fuzz seed 1107 f0). Learnt from the
  original's output on these probes.
- A conversion round trip through float from an int of any signedness
  is dropped: `(unsigned)(float)gi` is `MOVW A, _gi`, `(unsigned
  long)(float)gi` that and EXTW (NOFRTRIPS; l74r2 t1-t8; seed 1177 f4).
- A never-read float local stored from a call, read before: a converted
  value keeps only the call too (the call's own value is still stored)
  (NOFDSECALLR; l74r2 r1-r4; seed 1193 f1).
- A float stored through a pointer whose value reads through the same
  pointer, made with no float helper (a copy, a negation): the pointer
  loaded once and shared, at every level (NOFLVSH; l74r2 v1, v2, v4;
  seed 1158 f3). A value made by a float helper: the pointer read again
  after it, also for an integer store (`ps->l = (long)ps->f;` at -O 0,
  v7). Checked at run time that FTOL, FTOI and FMUL leave RW0 alone (our
  earlier form gave the same results), so that one was a difference in
  form, not wrong code.
- A test of a byte made from a float: the helper, ZEXT, then NEGW A
  before the branch, at every level (NOFBYTET; probe l74m2 n1-n4, n8,
  m1-m4; fuzz seed 1202 f3). ZEXT sets Z by itself (F2MC-16LX
  programming manual, ZEXT: "N R, Z *"), so the earlier form was right,
  only different.
- -O 1 and up: a float or double global set to a constant, then read in
  the same block, is read as the constant, as an integer one is (master's
  gconst_prop takes no floats) (NOFGCP; l74m2 c1-c13; seed 1129 f0).
  Past an if with no call, no store through a pointer and no label, the
  constant is still known; its test reads it too. A conversion of it, or
  arithmetic on constants only, is folded (`(int)gdd` is `MOVN A, #2`,
  `gdd * 2.0` is 5.0), but a comparison is not (`gdd > 1.0` still calls
  FCMPL). c12 (`gff = 2.5f; if (k) gff = 1.0f; gf = gff;` at -O 4) was
  different before and still is.
- -O 4 and the -K levels: the right side of `x *= L * R` on a double
  (or `x = x * P`, `x = P * x` written out) is ordered otherwise than a
  plain store's (NOFRCMPD, NOFRCMPDX; probe l75b; fuzz seed 1237 f1,
  where the order changed the last bit of a result). R a pair of plain
  leaves: R first, then L's second term with its op, then `*` L's first
  (`x *= (b / gx) * (a / 3.0)` is `((a / 3.0) / gx) * b`); `L / (r1 /
  r2)`: as `L * (r2 / r1)`; R a single leaf, L a pair: as written. Not
  done: `/=` (b14: the original makes it `x *= 1/P`, inverting each
  term), a worked-out L (b15: x itself joins the chain).
  Converted leaves (a conversion, a call, an element; probe l75h h1-h10,
  l75b b9): taken out and applied last, L's before R's, each with its
  sign, and made first into slots in source order; R's numerator taken
  out, its divisor waits: the next term divides by it (`l2 / r2`) or, a
  quotient, joins it (`l1 / (r2 * l2)`): `x *= (b / gx) * ((double)a /
  3.0)` is `(b / (gx * 3.0)) * (double)a`. (Probes l74b and l74h were
  overwritten by these by mistake in ba798be and are restored.)
- Refusal fixed (fuzz seed 1250 f1 at -O 4, "double temporary not
  planned"): the planner took a double ?: on the right only when it had
  no worked-out arm, the code generation whatever its arms; now both
  (NOPQFH).
- A double ?: on each side of an operation: each into its own temporary,
  the left first, both pushed from there, no copy of the left (at every
  level; NODCONDBOTH, NODCONDBOTH0 for -O 0's front slot; probe l76p
  p5, p6, q1-q6; gold d17_seed4 h4, l37_fold u12, o29_lbl g0 now
  match). Checked at run time at -O 0, -O 1 and -O 4.
- -O 0 to -O 3: a double stored through a pointer variable whose value
  holds a double ?: anywhere, not only at its top: the pointer loaded
  first and held, as for a ?: value (NODCONDPINA; l76p p3-p6).
  Not done: an array element's index made first at -O 0 and -O 1
  (p7), and `gi` known in A after its test in the other arm (q1).
  Wrong code found by fuzz seed 1294 (-O 1) in this change before it was
  pushed: `-x`, x worked out, put in a slot and its sign flipped there
  through RW0 (NODSPILLNEG) while RW0 held the pinned pointer. The
  same fault was already in the pushed builds for a ?: value
  (`*pd = gi ? (-(double)gu * a) : b;` at -O 1 to -O 3, probe l76w w1).
  The original flips the sign through RW1 while RW0 is pinned, and so
  now do we, in both sign flips (d_spill, d_snap); at -O 0 the pin's
  word reloads RW0, so RW0 is used there as before. Checked at run time
  at -O 0, -O 1 and -O 4.
- Wrong code in the existing compiler, master too, ints, -O 1 and up
  (found by running ext can.c's shape once it assembled):
  `if (gq[n].count == 0) return; gq[n].st++; gq[n].count--;` on an
  array of 6-byte structures read the row's scaled index before setting
  it (`MOVW A, RW4; MOVN A, #4; ADDW A; MOVW RW0, A`, then `RW4 = n * 6`):
  the scaled index's common temporary was set after the row member's
  (`.cse = .cse + 4`) made from it, the rule placing a new common value's
  setting after those already there passing one that reads it. It stops
  there now (NOCSEORDR; probe l77h m1-m3). Exposed since master's
  a67388e (a long's weight), which gave that temporary a register.
  Checked at run time at -O 1 and -O 4.
- Wrong code in the existing compiler, master too: the same row index
  kept in RW4 over a call (`r = snd(31)`), which keeps neither RW4 nor
  RW5. A value live through a call (live after it, not set by it) is
  never given RW4/RW5 now (NOX45CALL; probe l77h k1, k2). Not one only
  passed to it: the original keeps such an argument in RW4 (corpus
  adc.c adc_dimmer `y`, kernel.c). Checked at run time at -O 1 and -O 4.
- Wrong code in the existing compiler, master too, -O 1 and up (found
  by scanning the ext outputs for RW4/RW5 set, a call, then read): in a
  statement `.csb = pn * 14, *(&a + .csb).cob = *pw` the store's address
  `&a + RW4` (high_index's HISTMP, an `@RW4+sym` store made legal through
  RW7) was made at the statement's start, ahead of `.csb`'s setting,
  so from the RW4 left over from before a call. Now made after the
  index's last setting in the statement, when A is dead there, as the
  original does (`MOVW RW4, A` ... `MOVW A, #_a; ADDW A, RW5; MOVW RW7,
  A`), and not at all otherwise (NOHISTW; probe l77i, own code in the
  shape of ext sync.c proceedSYNC). Checked at run time at -O 1, -O 4,
  -K SPEED (the old build's result differs). NOCSEORDI (insert_first's
  setting kept after a common value's it reads) is there for the same
  shape but changes nothing seen.
- Ints, -O 1 and up: `tq[n].st++` with the row's byte offset a kept
  common value is stepped in place, `INCW @RW1+LI_1`, as the original
  does, not copied to RW4 and done through A (NOCSEINC; probe l77h k1,
  k2). Still different: with no call between, the original keeps the
  value the test read (`MOVW RW1, A` after `MOVW A, DTB:@RW2+_gq`) and
  stores `RW1 - 1` for the `--` (l77h m1-m3, k3).
- Invalid instructions in the existing compiler, master too, found by
  scanning the ext outputs (the original never makes them):
  `MOV A, @RW4+128` (a member at 128 or more, `gm.dt[box].b[i]`, ext
  canOpenDriver.c; RW4-RW7 take a byte's displacement): the displacement
  added before the register's setting from A (NODISP8; opt.rs
  disp8_legal; probe l77f; past a loop's label too, when no path reads
  the register before it is set again (NODISP8F; probe l77j, own code in
  the shape of ext canOpenDriver.c's receive loop; the original assembler,
  run on a test of our own, rejects `MOV A, @RW5+128` with E4541A "Value
  out of range", and takes `@RW1+128`; our assembler clone takes both,
  so the run-time check cannot see it); `MOVW A, @RW4+LI_2` (a static array's local
  label, ext can.c): high_index now takes LI_ labels too (NOHILI), and a
  store with no register to be had goes `MOVW A, #sym; ADDW A, RWn;
  MOVW @AL, AH` (NOHIALAH; probe l77g). Checked at run time at -O 0,
  -O 1, -O 4 and -K SPEED.
- Refusal fixed (-O 3 and up): `gdd[i] *= b * gx` in a loop the
  original unrolls ("double temporary not planned"). The copies' code
  takes the first copy's snapshot slot, then for every later copy the
  slot the first copy's right operand held hidden (the original: -8,
  then -16, LINK #16); the slot planner walked the body once. It walks
  an unrolled body twice now (NOPUNR; probe l77d h1). The function then
  falls to the retry without unrolling (its temporaries find no
  register, as before for others), so h1 is right but not the
  original's; h2-h4 differ in the unrolled loop's own registers (the
  array's address kept in RW1, a count in RW2), as int loops do on
  master (l77e u1, u2). Checked at run time at -O 1, -O 4, -K SPEED.
- Wrong code (invalid instruction) in the existing compiler, master too,
  ints: `gl[i] += b` (long) in a loop of 8 at -O 3 and up gave `MOVEA
  RW1, @RW4+_gl`: the pass making `@RWn+sym` (n >= 4) through A stopped
  its look for A's next setting at the next MOVEA (`MOVEA RW4,
  @RW4+_gl`, itself made through A). It passes a MOVEA into a word
  register now (NOHIMOVEA; probe l77e u2). Checked at run time at -O 1,
  -O 4 and -K SPEED.
- `a[i] op= r` on an element of a float array named by a symbol, the
  index worked out: the same at every level (seen from the original's
  output, probes l76y, l76z): the scaled index into RW0, `MOVEA RW1,
  @RW0+_a` for the read (before a plain right; after a right calling a
  helper, which waits in RL2 across it: `MOVL RL2, A; MOVEA ...; MOVL A,
  RL2`), the right into RL2 (negated there for `-=`, then FADD), `MOVL
  A, @RW1`, the helper, then `MOVL RL2, A; MOVEA RW0, @RW0+_a; MOVL A,
  RL2; MOVL @RW0, A` (and `MOVL A, RL2` for its value). Now the same
  (NOFIXPIN; float.rs f_ix_compound). Checked at run time at -O 0, -O 1,
  -O 4 and -K SPEED.
- The same on a member of a row of an array of structures (`gs[k &
  3].b *= b`): at -O 1 and up the member's offset added to the index
  (`MOVN A, #4; ADDW A`) and the rest as above. At -O 0 (an offset of 0
  too) the array's address in RW0 first (`MOVW RW0, #_gs`), the index in
  RW1, and each address their sum: `MOVW A, RW0; ADDW A, RW1; MOVW RW7,
  A` for the read (`@RW7+4`), into RW0 for the store (`@RW0+4`) (NOFIXMEM;
  probes l76z z6, l77c q1-q4). Checked at run time at -O 0, -O 1, -O 4
  and -K SPEED.
- With register variables, neither held index (double or float) is
  used: the index's register is renamed past RW3 there, where the
  original makes the address through A (`MOVW A, #_gdd; ADDW A, RW7`;
  probe l77b). Before this check, `ix_pin` gave `MOVEA RW7, @RW7+_gdd`,
  an instruction that does not exist (@RWn+disp16 is RW0-RW3 only), in
  the snapshot pushed as 189b4b4: the pass that makes such an address
  through A did not count `POPW A; POPW AH` as setting A. It does now
  (NOHIPOP), and the held index is off with register variables.
- Wrong code (invalid instruction) in the existing compiler, master too:
  a float stored to a member of a row of an array of structures in a
  loop, the row kept over a helper's call (`gs[i].b = 2.5f + i;`, probe
  l77a m1, -O 1 and up): `MOVL @RW7+_gs+4, A`, rejected by the linker
  (E4329L, the symbol past an 8-bit displacement). The pass making
  `@RWn+sym` (n >= 4) through A took MOV and MOVW stores only; MOVL now
  too (NOHIMOVL). Checked at run time at -O 1, -O 4 and -K SPEED.
- `a[i] op= r` on an element of a double array named by a symbol, the
  index worked out (`gdd[k & 3] *= b`): at every level the original makes
  the scaled index once, into RW0 (RW1 when the right is copied first by
  MOVSI, which takes RW0), and forms the element's address from it each
  time it is needed: `MOVEA RWn, @RW0+_gdd` for the read (the next free
  register), the MOVSI source (RW4 at -O 1 and up, RW0 at -O 0) and
  `MOVEA RW0, @RWx+_gdd` again for the store. Seen from its output
  (wc26 x.c); we did the whole index again for the store. Now the same
  (NODIXPIN; float.rs ix_pin, ix_pinned, ix_held; hooks in d_mem,
  reg_address, copy_o1 and struct_copy_in; probe l76x x1-x4, x6, also
  l75b b10, b11, o02_mulz z1, z3, o09_s83f f3, o30_plan t3). Checked at
  run time at -O 0, -O 1, -O 4 and -K SPEED. Not done: a float array
  (x5).
- Refusal fixed (fuzz seed 1321 f1, all levels, "MOVL RL2, A overwrites
  a pending RW4/RW5"): a float negated while RL2 holds a pending operand
  (`(float)gdd * ((-a) / (float)gd2)`). The original flips the sign in
  RL3 then (RW7), and with RL2 pending reads it and puts it back
  (`MOVL A, RL2; MOVL RL2, A`) before `MOVL A, RL3`; so do we (NOFNEGRL3;
  probe l76v v3).
- A negated float left worked out by a helper, the right too: the left
  kept in RL0 as it is, and negated only when used, after the right is in
  RL2 (same RL2 pair) (NOFNEGLATE; l76v v1, v2, v6). Checked at run time
  at -O 0, -O 1 and -O 4. Not done: `(-a) / gff` inside another
  operation (v4: the original makes -a first, in RL3).
- A written cast of a float or double to its own type is no cast at all:
  `(float)ps->f + a` loads `_ps` into RW0 before reading a, as `ps->f + a`
  does, at every level (NOFIDCAST; probe l74b b2; fuzz seed 1028 f2).
- -O 4 and the -K levels: `X op (double)k`, X worked out and the
  conversion copied to a slot at the statement's start, takes a second
  slot beside the copy's, so the next statement's temporary goes to -16
  (`gs.f = (b * b) / (double)k; gl = -(double)gl;` gives LINK #16) (NOHELDHID;
  probes l74e e1, e2, l74a a1-a5; fuzz seed 1028 f2; fixes l37_fold u9).

Fresh seeds after the rules above (December 2026): -O 4 1048-1071: 23 of
24 the same at run time, 1056 then fixed (see the x - x fold); -O 1
1072-1083: 12 of 12.

Master differences (int code, not wrong) seen with l74c c3 and its
follow-up: an int call value stored through `ps->i` loads the pointer
first into RW0 at -O 0 and -O 1 in the original (we store with
`MOVW A, _ps; MOVW @AL, AH`); at -O 4 `*pi = g2(3)` and `st[gk].i =
g2(3)` differ too.

More master differences (int code, not wrong; probes l74d d1, d6, d7,
l74e3 e1, wc22 k.c): `gc = gi;` (int into a char global) loads the int
with MOVW in the original, MOV (a byte) in ours, in a small file at every
level (narrow_loads?); `gc = k; gc = gi;` with k a parameter keeps the
first store in the original at -O 4, ours drops it.

Fuzz results with this round's compiler (runtime output compared, our
compiler against the original, both linked with lib905m.lib):
- -O 4, seeds 446-458 and 600-639: 37 of 44 the same.
- -K SPEED, seeds 506-524 and 640-669: 27 of 33 the same.
- -K SIZE, seeds 670-699: 27 of 30 the same.
Before this round, seeds 623, 659 and 697 stopped our compiler with an
internal error; all three now compile.
After the chain rules, fresh seeds: -O 4 700-729: 26 of 29 the same (725:
the original fails); -K SPEED 730-759: 27 of 29 (737: the original
fails); -K SIZE 760-789: 26 of 30 (773 was an internal error, now fixed).

## -O 1 rules found by fuzzing (fpfuzz seeds 169-322, O0 seed 92)

Each learnt by running the original on the generated program and then on
a reduced probe (named); each rule has a switch that turns it off.
- A float argument held in RL2 is pushed in its turn when a later argument
  calls a helper (NOHELDLAST, NOSNAPHELD; o20_ret, o21_held, o22_snap), and a
  float lvalue argument with a plain address is read again then rather than
  held (NOHELDFLV; o26_s203, o27_parg). `(double)f` already made for a held
  argument is reused (NOCONVCSE).
- A float `?:` on the left is made before the right's helper call
  (NOFCONDA; o23_s192).
- `x * 0.0` is 0.0 only for +0.0: `x * -(b - b)` is multiplied
  (NOZMULNEG), and `-(0.0)` pushes 0x8000000000000000 (NOZNEGPUSH; o24_nz).
  A product with a zero product as a factor, `(x * 0.0) * y`, is 0.0: x and
  y are worked out, each into a slot of its own, and 0.0 stored (NOZNEST;
  o34_znest z1). `0 * (a * b)`, a and b plain: 0.0 (NOZMULP; o30_plan).
- A double `?:` copied with RW0 holding a value: RW0 saved about the
  copies (NODCQSAVE; o25_ci).
- A float `||` as a test: no label number is taken for the unused arm, and
  the other-arm label is not carried into the next function (NOFCOTHER,
  NODQORL; o28_orq, o29_lbl).
- `return -(c ? a : b)` on doubles: the `?:` made into a temporary, then
  negated (NODRETNEG, NODRETNEGQ; o30_plan); `-*p` stored by way of a slot
  (NONEGPTR; o32_negp).
- A float constant as a test, or as an operand of `&&` and `||`, is its
  truth value; `&&` and `||` decided by a constant with a pure other
  operand fold, integers too (NOFKTEST, NOFKDECIDE; o31_lork).
- A pointer is not kept in RW4 across a float negate through RL2
  (NOFNEGHELD; o33_negreg).
- A float or double local never read: its stores of pure values dropped,
  their `._LINE`s kept, the local out of the frame (NODEADFL; o34_znest z4,
  z6, z7).
- `(long)(float)k`, k an int or unsigned int: `(long)k` (NOFRTRIPL;
  o34_znest z5).

- An integer return whose value holds a float `?:` numbers its exit
  label after the `?:`'s labels (NORETFCQI), and the closing `._LINE` is
  repeated after a float `?:`'s join whose value a helper converts
  (NOXJDUPF). (o25_ci, o39_rlbl)
- A float `?:`'s temporary, stored at the join, is read again before
  FTOI, FTOL or FTOD, as before FTEST (NOFCQRELDC; o40_fqr).
- A double `?:` on the right of an operator is made first, then the left
  pushed (from a slot if it is computed) (NODCONDF; o43_dq). At -O 0 that
  slot is at the frame's top, above the `?:` ones, and no other value
  takes it (NODCONDFF, NODCONDFH). The integer spill after a `?:`
  (`cond_spill_left`) is not used for doubles (NODQSPILL).
- At -O 1 the `?:` temporaries go after the locals only when the function
  has a local of the program's own; with temporaries alone they come
  first (NODCTLATEU; o43_dq, o04_condmul, d17_seed4 h5, d18_order h3).
- -O 0, `x op (int)(c ? d1 : d2)` on words with x computed: x stored in a
  word after the `?:`'s temporary, the operation done on it (NOFQSPILL;
  o25_ci).
- -O 0, `*p op= r` (float or double, through a plain pointer variable or
  member) with a double `?:` in r, whose copies count in RW0: the pointer
  is kept in a word at the frame's top (`MOVW A, _p; MOVW @RW3+-2, A`),
  RW0 is loaded from it for the read and again for the store; a float's
  old value is kept in a long word below it, a double's copied from the
  word's address (NOPINW; o42_pfq, o44_pfq2, fuzz seeds 116, 131).

Not matched yet (layout only, the values agree): label numbers after a
folded test, the order slots are reused in, some register choices
(o25 c1, o27 p1 at -O 4, o33), `(double)a` reused across statements (o26
r5), a loop-invariant conversion hoisted (o26 r4). At -O 0 the original
keeps the left int of an operator in a frame word when the right side
copies a struct (fuzz seeds 116, 131: ours stops with an internal error,
no wrong code; fixed since by NOFQSPILL and NOPINW).
- Integer layout differences in master met by the float probes: a long
  `?:` as the left operand of MULL/DIVL is made first by the original
  (kept in RL0 at -O 1, in its temporary at -O 0) while ours loads RL2
  first, and at -O 1 keeps a needless temporary (o40_fqr f4, f5); in
  `gi + (k ? 1 : 2) + (int)(k ? b : 1.0)` the original makes the left sum
  first (o39_rlbl r5). At -O 3 the original folds `if (k) ... (k ? b :
  1.0)` to b and `k ? x0 : x0` to x0 (o39_rlbl r6, o25_ci c2). -O 0
  `gf[i] op= r` with a double `?:` in r keeps the scaled index in the
  frame word (o42_pfq q3; ours recomputes it, same value).

The original makes no output for O1 seed 278 (GERR); and at -O 1 its
buffer for a returned double can overlap the arguments (seed 125, not
modelled).

### A float's negated zero converted (wrong value before)

`(double)-(a - a)`, a a float: the original folds `a - a` to a float zero
but does not fold the negation or the conversion: `MOVN A, #0; ZEXTW;
MOVL RL0, A; MOVW A, #32768; XORW RW1, A; MOVL A, RL0; CALLP FTOD`, so the
value is -0.0. Ours took the whole as the double constant 0.0 (constants
never hold -0.0), so `41.0 / -(a - a)` gave +inf for -inf, and `gdd =
-(a - a)` stored +0.0, at -O 1 and up (at -O 0 the fold is not made).
Now such a conversion is not a constant (NOFNEGZCV; probe l63 n1-n6 at
-O 0, -O 1, -K SPEED; fuzz seed 973 f0 at -K SPEED).

### Hidden slots of an element read in place (all levels)

`((d * c) - gd[1]) - (a * b)`: the left operand is spilled to -16, the
right to -8, though -8 is free; with `- a` for `- gd[1]` to -8 (probes
l66j j1-j13, l66k k3, k8 at -O 0, -O 1, -K SPEED). The same for any of
`+ - * /`, for an element, member or `*p` on the right read in place,
and for one on the left of a commutative operation whose right is worked
out first (j9, j10); not when the other operand is a plain variable or a
constant, nor for an object the statement copied first (o14_dcse e7). A
right operand hoisted into a slot does the same when the left is not a
plain variable (`(gd[1] - (d * c)) - (gd[1] + d)`, l66h h1, h3, h9; `(a
- (d * c))`: not, h7, k13). Modelled as for a negated variable after a
conversion (NOFNEGHID): two slots taken and given back, so that the next
slot taken, the result's, is the higher of them (NOLVHID). Fixes l65 q5,
q23, q37 at -O 0.

### When a statement copy is made (-O 1 and up)

A double object read twice in a statement is copied to a slot first
(DCSE). The original makes the copy at the object's first read: at the
statement's start when nothing is worked out before it (`(gd[1] - d) -
(gd[1] + c)`, `(d - gd[1]) - ...`, `(d - (c * gd[1])) - gd[1]`: probes
l67c c2, c3, c11), but after a left operand worked out before it, which
is spilled first (`((d * c) - gd[1]) - (gd[1] + d)`: d * c to -8, gd[1]
copied to -16, then -8 and -16 read; c1, c4-c8, c10, c12), and after a
right operand of `-` or `/` worked out first (`(gd[1] - (d * c)) -
...`: l66h h1, h2, h5, h6, h11) (NODCSELAZY, NODCSELAZYB). Not for the
worked-out leaves a -O 4 chain copies (those at the start, h3, h7), nor
for conversions. Not known: a commutative operation whose right operand
is worked out first.

A call at the statement's root (`return g(gd[1] - (d * c), gd[1] + d)`,
`gv(gd[1], gd[2], gd[1])`) has its arguments' objects copied the same
way, no call, assignment or `++` inside them (NODCSECALL; probes l66h
h8, l69f f1-f12, all twelve differing before). The arguments are made
left to right; an object first read after an argument worked out is
copied after it (after the held arguments when it is read in one pushed
at once: `gv(a * b, gd[1], gd[1])`, f7) (NODCSELAZYARG). A held argument
that is such a copy is pushed from it in its turn, not copied again
(NODCSEARG; f3, f5, f10).

### A negated value worked out, spilled (all levels)

`-(a * b) - (c * d)`: the product goes to its slot and its sign is
flipped there (`MOVEA RW0, @RW3+-8; MOV A, #128; XOR @RW0+7, A`), at -O
0, -O 1 and -K SPEED alike; ours pushed it negated and popped it back
(NODSPILLNEG; probe l68n n1-n12, l66h h12, l34 t8). `(c * d) - -(a *
b)` stops the original (section 3).

### Constants carried along the code (src/fprop.rs, -O 1 and up)

Learnt from the original's output on our probes (wc8 e, p, z; l70e,
l70p, l70z; l71v, l71r, l71q, l71t; l72a-m) and fuzz seed 1021, and
checked in the emulator there.

- A float or double local's known constant is read in its place in `if`
  and `switch` arms, in loops that do not set it, and after an `if`
  whose arms do not set it (e1-e3, e10-e14). A local set in either arm
  is not known after the `if`, even to the same constant (e7-e9); one set
  anywhere in a loop is not known in it (e5). At a case label: what was
  known on entering the switch. Parameters are not carried. A goto or a
  label anywhere: nothing is carried (NOFPROP).
- At -O 4 the constants are carried before the chains are put in order
  (freassoc), so `x0 = 53.0; if (k) gd[2] += (x0 * gs.d) * b;` becomes
  `(b * 53.0) * gs.d` with gs.d copied, as the original's (seed 1021 f3,
  a 1-ulp difference before; NOFPROPEARLY).
- A constant store whose next store in the same list comes before any
  read: dropped (e6), unless an `if` or a loop lies between (l72e e3 at
  -O 1; NOFDEADCF).
- Below -O 3 a local whose reads were carried keeps its slot and its
  constant store though nothing reads it now (z3 at -O 1 and -O 2); from
  -O 3 and -K SIZE up it goes (NOFPIN).
- Dead stores (src/fprop.rs dse): a pure store to a float or double
  local that nothing reads before the next store or the end goes, again
  until none is left (z3, z7, z9, z10; NOFDSE). A value with a call stays
  (z4). In a loop or a switch, a local read anywhere in it is live all
  through it. Locals never read as written go first (early), then the
  others (late); the difference shows in the `if`s they leave empty
  (below).
- -O 4 only: a local read only by pure stores to itself (`x = x * b` in a
  loop) loses every store (z5; NOFSELF). The original also deletes the
  loop itself (`while (k--) ;` leaves one `DECW` of k, `while (k > 0)
  k--;` nothing; probes l73y, l73y2): an integer optimisation, not done.
- A local vanishes, with no symbol and no line for its declaration
  (NOFVANISH; v1-v3, v8, v10, q1-q4, q6, q7, q10, r1, r5, z8), when it is
  never read (`x += e` counts as a store), every store is pure, none is
  in a loop or a switch, one at least is in an `if`'s arm, and each such
  `if` has a pure test and nothing but stores to it. Its `if`s are gone
  with their lines; a store outside them keeps its line (v3). A call
  setting it (v4), a test with a side effect (v5), a call in the arm (v6),
  other code in the `if` (r4, r6) or a loop (v9, r2) keep it. Its labels
  are still taken: two for an `if`, three for an `if`/`else`.
- An `if` left with no code by dropped stores goes too (NOFDEADIF), its
  labels taken, its line kept and its test made when it has a side
  effect (v4, v5); a then arm's dropped stores lose their lines. When the
  stores went late (their local was read as written) and the `if` was
  in an else arm in braces, the outer `if` is made as one with no else,
  jumping to its first label, the else's label still taken (l72f-i, m
  f1; seed 1021 f3; NOFELSEGONE); an early one (l72a-c, j) or an `else
  if` (m f2) leaves the else as it was. At -O 1 the original also keeps
  `BRA L_24; L_23: L_24:` there (m f1, l72g, l72i at -O 1): not matched.
- A dropped store that was a loop's whole body: its line made once (the
  mark used to leak into `._LINE` as 0x40000000 + line; r2).
- What a carried constant makes constant is folded, inside out, as the
  original does: `(int)x0` (`MOV A, #24`), `x0 * 2.0`, `(float)x0`, `x0 >
  3.0`, and `x0 + 1.0 + b` as `b + 25.65` (the folded constant put on the
  right of + and *, as a written one) (probe l74k k1-k10; fuzz seed 1029
  f5; NOFREFOLD). Both carriers do it: dcopy_prop's straight-line copies
  and fprop's.
- A local read only under a test known false (`if (0)`, `if (!21.99)`)
  counts as never read: its stores go and it vanishes, symbol and
  declaration line too (probe l74n n6, n7; fuzz seed 1032 f2; NOFDEADARM,
  NOFVANDEAD).
- -O 1 and up: a ?: (or other value needing a frame temporary) under a
  test known false takes no frame room, though it keeps its label number
  (probe l74w w1-w4; fuzz seed 1032 f2 `LINK #0`; NOFDEADTMP).
- -O 3 and up: a float or double local's constant store before an `if`
  whose then arm sets it is sunk into an else, as an integer's is
  (opt::sink_to_else; wc8 e7, e8, l70p p6, l72e e3, l72g; NOFSINK).
- Not matched: the lines and register of a loop whose body was a dead
  `if` (v9, t2, t3: the original ends it on the next token's line and
  puts k in RW0); l72e e1 at -O 3 and up.

## Wrong code in master, found on the way

### A long spill's read-back between a test and its branch (NOLSPILLPS)

`lspill_apply` (src/opt.rs) gives a long temporary a pair that register
variables hold, saving their words in the frame and reading them back
after the run. With no read in straight code after it, the read-back went
just after the run, which may be the instruction setting the flags for a
conditional branch: `ORL A, RL0`, `MOVW RW1, @RW3-42`, `MOVW RW0, @RW3-44`,
`BEQ`. MOVW sets N and Z, so the branch tested RW0. Now a read-back put
right before a conditional branch is wrapped in `PUSHW PS` / `POPW PS`.
Seen through floats (fuzz seed 967 at -K SPEED, once its internal error
was fixed); the integer cases tried do not reach it.

### A register variable in RW0 under a scratch RL0 (NOFHOLDFR)

Code generation writes register variables as VWn and leaves scratch
registers to `finalize_regs` (src/opt.rs), which moves each variable to a
word the code does not use. When the code uses every word, nothing moves:
in fuzz seed 941 f0 at -K SPEED (`int k` read often, so kept in a
register) a float product `(gs.f - a) * ((float)guc * (float)k)` held its
left in RL0 and the inner product's in RL3, so k went to RW0 under them,
and `(float)k` read the float's low word; the long test before it,
`gs.i | (k + gl)`, held its left in RL0 over k too. The original keeps
such a float's left in a frame temporary when a variable has RW0 or RW1
and the right operand holds a value of its own (in RL3), else in RL3
(probe o10_hold h2). Ours now does the same (planned in cond_temps,
float.rs fhold_plan); with RL0 free, the long's hold moves off RW0 as
before. The general case, a variable with no free word left, is still
not detected by `finalize_regs`.

Found by the float fuzzer at -O 4 (seeds 800-829), all three in integer
or shared code:
- A narrowing cast tested for zero, `if ((unsigned int)x)` with x a long
  (at every level): the long was loaded with MOVL and the branch taken on
  its flags, so all 32 bits were tested. The original adds `NEGW A` (and
  `ZEXT` before it for a byte), testing the low word (probe l48).
  NONARROWT. This miscompiled our own runtime: in rtlfp_fmul, `if
  ((u16)ll) m |= 1;` set the sticky bit whenever ll was not zero, so a
  product exactly halfway between two floats whose low 16 bits were zero
  rounded up: 17012.0f * 17012.0f gave 0x4D8A0025, lib905m.lib 0x4D8A0024
  (seed 829; run: `rtlfpc.c` compiled by the original links and gives the
  library's answer, ours did not). `rtlfpc.asm` is regenerated, and the
  data set fixed/s_multie.c added (it fails with the old runtime).
- A loop whose body ends in an if that made no code (`for (j = 0; j < 2;
  j++) { if (b) { } }`) at -O 3 and up: the late pass's step join renamed
  the body's own top label, which the jump back still used, so the
  assembly named a label that was never defined (seed 805, link error).
  The step join now leaves the top label alone (NOSJTOP). The original
  removes the empty loop altogether; that is not matched.
- `ps->f = f0(1.0f, ps->d, (int)(float)guc)` (seed 814; also an integer
  member as the target): an internal error, "RW0 live across a struct
  copy". The double argument is copied to its slot by MOVSI (counting in
  RW0) while a later argument is worked out; the store's pointer was in
  RW0. Like the original, the pointer now goes in RW1 (NOHELDCOPY; probe
  l47, matches at -O 0 and -O 1).

Far data (-model LARGE or COMPACT), all three in integer code too, found
with our own probes compiled by the original (l02_madr, l03_padd,
l08_valj, l09_pst, l10_psth, l11_psts):
- The address of a member of a far struct (`&s.t`, `&ps->t`, a member
  copy, a chain of members) was made as `MOVL A, #_s; MOVN A, #10; ADDW
  A`: the 16-bit add loses the bank on a carry. The original adds the
  offset as a long (`MOVL A, #_s+10`, or `MOVN A, #10; ZEXTW; ADDL A,
  ...`). Fixed by faraddr.rs (NOFARMADDR, NOFARMADDRL).
- `q = pa[i] + 1` with q far: the bank load for q was put between the
  element read (`ADDL A, ADB:@RW0`) and the store, over the sum in A.
  NOVIAPTRADD counts an ADDL/SUBL through a far register as a read of A.
- A long or float stored through a far pointer (`ps->l = a`, `ps->l = ia`,
  `ps->f = x * x`, `ps->l = -a`): ADB was set to the pointer's bank, then
  the value's own far reads (or a helper call) loaded another bank over
  it, so the store went to the wrong bank. The original keeps the
  pointer in RL0 and the value in RL2 and sets ADB again from RW1; a
  value made by a helper (FMUL, MULL, DIVL, ITOF) is made first and kept
  in RL0, the address then in RW4. NOFARLVAR, NOFARLCOMP.
- `ps->l = fi()`, an int call's result widened to long and stored through
  a far pointer: the value was made without its EXTW/ZEXTW, so the high
  word was whatever the call left in AH (l17_lcall). NOFARLCAST.

- -O 1 far data: a struct copy (MEMCPYFF) was taken as no call, so a
  loop counter could be kept in RW4 across it (`for (i = 0; i < n; i++)
  s = t;`, l22_fblk); MEMCPYFF changes RW4 and RW5 (run in the
  emulator: lib905l.lib's MEMCPYFF called with markers in RW0-RW7, probe
  `hm` of the fuzz work; it changes RW4 and RW5 only, and copies
  correctly). NOFARBLKCALL counts every far block copy, and every double
  read from a member or through a pointer, as a call; and no RW0 save is
  made about a far copy (it does not count in RW0; NOFARNOSAVE).

- Far data, a long read through a far pointer with a call in the other
  operand (`gx = ql[k] + fl(k)`, `fl(k) + ql[k]`, `fl(k) - ql[k]`, `&`,
  `|`; l24_flcall): master set the element's address and ADB, made the
  call, then read `ADB:@RW0` after it; a called function sets ADB as it
  likes (none of the original's functions saves it), so the read went to
  whatever bank the callee left. Worse, with the call on the left its
  result was kept in RL0 and the bank pass then kept the index in RL0 too
  (`MOVL RL0, A` over it), so the sum used the index for the call's
  value. The original reads the element into RL0 before the call (left)
  or keeps the call's value in RL0 and makes the address in RW4, the bank
  set before the index (right). NOFARLCALL; the bank at the mark in the
  long-keep branch, NOLONGHERE. With ANDL/ORL/XORL the bank load for the
  store also replaced the result (`ANDL A, ADB:@RW4; MOV A, #bnksym _gx`):
  NOVIAPTRBIT.
- Far data, a word value kept in a register over a call and then added
  to (`gi = ps->b + fi(k) + ps->a`, l25_fwcall w7): the bank pass put the
  next bank load straight after `CALLP`, before the argument's `POPW AH`;
  `MOV A, #bnksym` moves AL (the call's value) into AH and the pop then
  replaced it, so `ADDW RW0, A` added the bank number. An operation from A
  into a register (`ADDW RW0, A`) now gives A up as a move does
  (NOREGOPSINK).
- `pl[k] = ql[k] + fl(k)` (a far element stored from a value with a far
  element read and a call): master stored into `ql[k]`, not `pl[k]` (RW0,
  the destination's address, replaced by the source's), and read `ql[k]`
  after the call with ADB set before it. Master now stops with an internal
  error there ("far store with a call on the right"), which is safe; the
  original's form, with frame temporaries, is not done yet.
- `-O 1 -model LARGE`: the reload of a far variable just stored was kept
  (`MOVW ADB:_i, A; MOVW A, ADB:_i; BEQ`; the original tests the store's
  flags, as with near data). Not wrong code (NORLMEMF; s05_lnot).

Found in this branch's own float code and fixed (no switch kept where
the old form was simply wrong): a far float operand's bank set between
its read and `MOVL RL2, A` (l13_fbin; NOFARFORD, NORL2SINK); a helper's
result in A replaced by a bank load before `MOVL RL2, A` (o26_s203 r1;
NOCALLKEEP); `ps->f op= y` with a helper in y (s10_pinrd; NOFARFOP);
`ps->d = f0(b, b, ...)`, a double stored through a far pointer from a
call with a held argument: the held argument put in RL0 over the
pointer kept there, so the copy went through the float's bits as an
address (s11_mcall g1 -model LARGE; NOFARPRERT: the value's registers
start past RL0, the held argument in RL3, then RW4; a float constant on
the left of a helper loaded after the right side, not held (NOFARFKL)).

- A block copy whose count register RW0 holds a parameter, first thing in
  the function at -O 1 (`gs.t = gt; gl = k;`, o41_r0cp): master counts
  the copy in RW1 (MOVSI counts in RW0), so the copy's length is the
  parameter's value. On this branch the value is saved about the copy
  and restored into VW0 (NOVW0REST), as the original does.

Each is fixed on this branch with the switch named; master still has it:
- NOFNEGFIX, NOFNEGHELD (opt.rs finalize_regs): a register live across the
  float negate's RL2 sequence was reused.
- NOLEAFOP4 keeps a leaf's left operand in RW4 across a float helper
  (DTOI changes RW4); NOLEAFOP4F.
- The stale `cond_other` label after a float test (NOFCOTHER).
- At -O 1 master does not fold `x || 1` on integers (a missed
  optimisation only); NOFKDECIDE.

## A test on a constant, known false (2026-12-17)

`if (0) ...`, `if (3 == 0) ...` from -O 1 with -g; probes m02eh to m06eh
(mrc-float-kit). `src/emptyhead.rs` and the `NOLITIF` branch in
`codegen.rs`.

- Labels: the arm left out takes all the labels it would have taken
  (NOLITGEN, NOLITGENB with an else, NOLITGENE a dead else): it is given
  and taken back. One label only in the late pass of -O 3 (NOLITLATE).
- Just after a label also fallen into, the two ends are one label with the
  later number (NOLITJOIN); an exit label that only such an arm asked for
  goes to the body's last label (NOEHEXIT).
- The line: moved to just before the next label or after the next branch;
  dropped just after a label fallen into, after a branch, at the function's
  start (register parameters' copies not counted, NOEHPAR), straight after
  another one, or when it would land after a jump with a label next
  (NOEHBRA). With no label or branch to come and no exit label it stays in
  place.
- Not matched: at -O 3, a label or so per function where such an `if`
  stands before or in a loop (m03eh rdw, m04eh q6); a dead `while` with a
  live else-if (m06eh q8); a dead `break` or `continue` repeats its line
  after the loop (m04eh q9, m05eh r6).

## Loops round a loop unrolled whole (2026-12-17)

Probe m07un, exact at -O 3, -O 4 and -K SPEED. A loop holding one that was
unrolled whole is not itself unrolled (NOUNRNEST). The copies' lines are
given at -O 3 as at -O 4 (NOINLNMARK), and when the inner loop ends the
body the outer loop's closing pair of lines is left out (NOUNRLASTW).

## Loop lines and tops (2026-12-17)

Probes m08ln (exact at -O 1) and m09ln.

- -O 1: `while (1)` has no closing line after its jump back where `for (;;)`
  has none (NOW1NOLN).
- -O 1: a while whose body ends in a while loop gives no closing line before
  its test (NOENDLOOPLN). Open: one ending in a do loop, whose own last line
  goes instead (m09ln c6); a for with a step, its pair of lines (c5).
- Code shared by a loop's top and the way into it (cross_jump): put ahead
  of the top's line at -O 1 (NOXJTOPLN), not shared at all at -O 3
  (NOXJTOP3).
- -O 3: a while after a set of something its test doesn't read is guarded
  (NOWFGINIT).
- Counting: a function's parameter symbols are printed just before it, so
  one whose registers differ spoils the one before it too. 27 of the 284
  ext functions differing at -O 1 are only that.

## Parameters written in the function (2026-12-17)

Probe m10pa. A parameter first met as a for loop's init is not loaded on
entry (NOPDEADFOR, d1). Open: from -O 1 the original follows a parameter's
value as a local's (d3, d7: `i = 4; b(i); b(i);` passes 4 twice, no store
left; d5: `i = gi` read again as gi). Letting local_const take parameters
gets the reads but leaves the store and its register; no ext function
gains.

## A word op= a long; a ?: stored through a pointer; kept reads (gold probes w3a-w7a, m21-m24)

- `x op= L`, x a byte or word and L a long, is `x = (T)((long)x op L)`, x's
  address made once (`src/oplong.rs`, `NONARROWL`). An operand in memory or a
  constant is the instruction's own; a computed one goes into RL2 (RL3 when
  RW4 holds the address). The helpers (MULL, DIVL, MODL) take the element in
  RL3 and the address is made again after. In far data only `/` and `%` go
  this way; the others use the low words, which is right but not the
  original's form.
- `p->m = c ? x : y` at -O 0: the pointer is always put aside. A ?: of exactly
  the target's type is stored in each arm through it; of another type it goes
  through its own temporary and is stored once (`cond_in_arms`, `NOCSPTY`).
- A ?: whose test is a constant is its chosen arm: no branch, no label number
  (`NOCONDFOLD2`).
- A left side spilled about a ?: has its slot planned whether used or not;
  `temps_sync` passes over an unused one (`NOTEMPSYNC`).
- A word read through memory is kept for later reads over dominated paths
  (`src/avail.rs`, `NOAVAIL`) until a call, a store to memory, or a change to
  a variable of its address. A non-static volatile object in the file stops
  this for reads through pointers when a function also names an ordinary
  static-storage object (`NOPTRVOL`).
- The registers given are checked against the code before by a fixed point
  over every path (`bankchk::alloc`, `NOALLOCFIX`); a function that fails is
  made again more simply, at the last by `src/simple.rs`.
- At -O 3 a loop's entry test passed by a jump (`a || b`) goes to a label of
  its own, ahead of what is set past the test, then the loop's top
  (`NOGLAND`; probe x1a). Still open there: a plain `a || b` loop is entered
  at its test by ours, at a copy of it by the original, and the constant
  compare leading `n < 3 && p || q` is not dropped by ours.
- RW4 to RW7 take no symbol as displacement. The original keeps such an index
  in the frame (probe x2a); ours makes the function again (`NOLEGSYM2`).
- A struct's member kept in a register past `if (s.v == 5) return ...;` is
  used by the next store to that member for its value only, and not after it
  (`NOPMIFST`; probes x3a, x3b). Before, the store itself was lost.
- `p->m op= c ? x : y` at -O 0: the frame holds, from the top, the pointer,
  the old value, the outer ?: and the inner ones below it (`NOCSPIN`,
  `NOCSPSUB`, `NOCSPNEAR`; probes x4a, x4b). Open: `*=`, a byte member, and
  `*p -=` through a plain pointer.
- An operand past the first of `&&` or `||` that works something out (`x & 2`,
  `(x + 1) > y`, `~x`; not a plain comparison of variables) takes a label more
  at every level, and the test's line again from -O 1 (`NOARITHOP`; probes
  x5f-x5k). An unsigned value `< 0` takes the line only.
- Wrong code fixed: at -O 3 the copied entry test of a loop made its start
  value again where that value does something: `for (n = in(); n; n--)` called
  in() twice, `n = k++` stepped k twice, a volatile was read twice. The test
  now reads the variable (`NOGUEFF`; probe y1c, loopgen programs).
- -O 3, a `for` whose test does not read the variable it sets has a copied
  entry test too (`NOFORGUARD`; probe y1a). A constant start value is set past
  that test when the loop, not entered, leaves it unread (`NOGSINK`,
  src/gsink.rs; probe y1d).
- The copied entry test: inside `&&` and `||` a constant goes on the right and
  a decided comparison is dropped (`NOGFOLD`); an `||` one of whose tests the
  start value passes is known to pass (`NOFTPOR`; probe y1a).
- -O 3, loop tests of two parts (probe y1c, all 108 forms): in the first pass
  a label fewer when the second part takes none of its own (`NOFIRSTPL`); in
  the late pass an `||`'s landing is the loop's first label (`NOGLANDA`) and
  the second part's own label is counted at both copies (`NOLATEOR`). Open: a
  volatile second part, one label too many at the end.
- -O 3, the two closing lines of a `for` go after the line of the bottom
  test's first operand that has one (`NOCLOSEMV`), a `while`'s top has the
  `while`'s own line (`NOWHTOPLN`), and a `while` testing through a pointer is
  guarded too (`NOWFDEREF`; probe y1e). The constant start value is not set
  past a test with a line marker inside it (src/gsink.rs).
- Not our wrong code: memgen 178 LARGE -O 3 and 139 LARGE are too big for
  their memory. The linker now says so (E4364L, W1306L, W1308L).
- -O 1, closing lines of nested loops (probes y2a, y2b, every outer/inner
  pair): a body ending in a while or a switch is entered at the test without
  markers, as one ending in a for (`NOENTMWH`); a switch ending a stepped
  loop breaks to the step itself (`NOSWSTEP`); a while or `for (;;)` ending
  in a for has no closing line of its own (`NOENDLOOPFR`), and a do ending a
  while gives its closing line once (`NODOWLWH`, any loop `NODOWLANY`); a
  break's line dropped with an outer loop's step still counts for the branch
  out (`NOBRKLN`).
- -O 1, loops without a test, `for (;;)` and `while (1)` (probes y2b-y2e): a
  break's label is numbered after the if's own two (`NOAWBF`); a last `if (c)
  break;` branches back to the top (`NOINVTOP`); the closing lines go after
  the jump back when the body ends in a statement, a do or such an if
  (`NOFORXBRK`, with a continue `NOINFCONT`, with a step `NOINFSTEP`); the
  line of a break ending a last switch goes there too (`NOINFBRKLN`); an if
  holding a while keeps its branch to the top (`NOLXNEXT2`).
- -O 1, a stepped loop ending in an if that holds a loop or a switch: the
  step's label after both (`NOLAZYLOOP`). A continue's line goes when the code
  before the loop's end runs on into it (`NOINVBACKF`), and no closing line
  after a last inner loop (`NOCONTLOOP`).
  Open: a last `case x: return;`; `if (m) continue; if (g) break;` ending a
  `while (g)` or a stepped loop.
- Open from -O 1 (probe x5j): `a + b > 3 || a + b < 5` keeps the sum in a
  register.
- Wrong code fixed, COMPACT and LARGE: a call's result put straight into a
  variable's register with no line marker after it lost to the next bank load
  (`NORETVAR`); `n = *q++` with q in the frame, read through RL0 when the
  pointer had been given RL2 (`NORL0TMPRD`). Both found by loopgen programs.
- -O 1 and up, volatile words (src/volord.rs, `NOVOLORDER`; probes vo1, vo2):
  every volatile word an expression reads is read first, in the order written,
  each into a register, the first left in A when the expression starts from it.
  A volatile word compared with a computed value is tested the other way round
  in a branch (`NOVOLCMP`, `NOVOLCMPL`); a volatile byte less another keeps the
  first in a register (`NOVOLSUBB`). Open: bytes in longer expressions.
- -O 1 and up, a constant less a byte: the constant first, the byte over it; an
  element's address takes a register for the constant (`NOKSUBB`; probe sk1).
- -O 1 and up, a computed shift count takes a register of its own before RW4
  (`NOSHCB`; probe sh2), a long's goes to RW4 through A (`NOMDLMEM`).
- -O 1, a loop whose body is one if left by a jump: three markers after the
  step (`NONBDUP`; probe lr1).
- -O 1 and up, byte locals in registers: `h = y op h` (`NORVOP1R`: was
  `ADD RW0, A`, which does not assemble), `*= /= %=` extended back
  (`NORVMUL`), the operand still in A (`NORVOPA`, `NORVOPK`).
- -O 1 and up, kept values: a step on a copy of a parameter (`NOPARCOMP`), a
  call through a pointer kept in a register (`NOFPREG`), `t[i++] = v`
  (`NOPOSTTMP`), an index at its last use (`NODEADIXANY`), a load at an index
  in RW4/RW5 (`NOIX45LD`), a local loaded through another and kept over a call
  (`NODEREFIG`), A dead past one-operand instructions and register copies
  (`NOPDUNARY`, `NOPDRR1`). Probes z4-z9.
- Wrong code fixed, every level: `ti[i++] = r` after a statement reading
  volatile words could load i straight into RW0 and then add to an A that did
  not hold it. The mark "the last line is a volatile load" was a position in
  the output, and a trial taken back left that position to another line. The
  mark now holds the line's text and ends with the statement. Found by
  volgen.py (random programs of volatile words and byte locals) v27 and v61.
- Wrong code fixed, every level: `a[i] = (x = f())` and `a[i] = a[j] = f()`
  called f twice in SMALL and MEDIUM, as the inner value could not be read
  back simply. The index and the value are now kept and the value stored twice
  (`NOCHAINKEEP`). `h = g = v` and `if ((g = v) == 3)` read the volatile word v
  twice; now once (`NOVOLASN`). callgen.py makes random programs of these.
- -O 0, `*p = x = f()` loads p first (`NOPTRCHAIN`); `x & 255` of a word is a
  byte operand beside a computed side (`NOAND255B`).
- A byte table's element given a call's value: the index first, the call, then
  the address (`NOBYTECALL`, -O 0; probes o0a-o0c). At -O 1 to 3 the address
  comes after the call, unless the index is in a register (`NOBYTECALL1`).
- -O 1 and up, a step or store inside an expression whose local is not read
  afterwards: only the value is made, `g = ++i` as `g = i + 1` (`NODEADSTEP`;
  probe ds1, all but a2, a5 and c7).
- More wrong code found by callgen.py and one-statement programs (mkone.py),
  all fixed, each with its opt-out:
  - `y = 2; if ((y = f()) < 9) ...; return y;` kept using 2 at -O 1 and up: a
    condition's own stores now end what was known (`NOCONDKILL`).
  - `g = *p = v` stored the pointer for g (`NOPTRNOTA`, `NOPTRWANT`): the
    value of a store through a pointer is not what is left in A.
  - Longer chains: the register last loaded, not the next free one
    (`NOCHAINREG`); a copy split across RL2 and RW4 (`NOSPLITOV`); a long
    to a computed address worked out value first (`NOLVALFIRST`); three-deep
    chains at -O 0 MEDIUM took RW3, the frame pointer (`NORT3`).
  - `g = *q = c ? a : b`: each arm stores, then the target is read
    (`NOCONDWANT`); in `ti[i] = x = c ? f() : i` the index goes first, else
    the value took its register (`NOCHAINCOND`).
  - After `ADDW RWk, A` A is not the value (`NOREGONLY`).
  - LARGE, `p->l = f()` with an int f: extended again (`NOFARLCAST1`).
  - No byte operation takes AH: `*b -= f();` did not assemble in LARGE. The
    word form is used (in `emit`, `emit0` and the `@RL` path).
  - A byte target's value from a wider one: cut (chain_keep, `NOCHAINCUT`:
    `ti[i] = tb[j] = r` stored all of r).
  - A byte local set from a word in memory and left in A for the next
    statement lost its cut: `UC y; y = r; return y + 7;` returned r + 7
    (`NONARPROP2`, `NOFWDNAR`; probes nc1, nc2, now as the original). So did
    `h = y = w` for a dead y (`NODEADNAR`; probe nc3).
  - `signed char`: `--y`, `++y` as a value were byte steps, which zero-extend,
    so `while (--y >= 0)` never ended. Now a word step and EXT, as the
    original, every level (`NOSBSTEP`; probe nc4, exact).
  - LARGE, `*q = (tl[j] ^= f() + g())`: the calls took the element's address
    register and bank. Such a statement is now made again with its temporaries
    in the frame (`NOADBPAST`).
  - -O 3, a loop tested before it is entered: what it keeps is not read after
    it, as the loop may not run (`NOSKIPKEEP`; `for (; k < n; k++) f(r * 5);
    h = r * 5;` used an unset register; probes lh1, lh2, as the original).
  - A chain into `sym[i + k]` at -O 1: the offset added first, as the
    original; `MOVEA RW4, @RW4+_ti` does not assemble (`NOCHAINDISP`).
  - LARGE -O 1, a local set in a stored value shared the register of the
    pointer stored through (`NOSIBINT2`; callgen c249).
  Results: callgen 1600/1600 and 1608/1608 (two seed sets), one-statement
  programs 320/320, all program sets as before.
- Open, -O 0 (probes vgw27, vgw61, o0a-o0c, ch2): volatile words in an
  expression with a pointer or a computed side are all read first; `(r & 255)
  + (1 << n)` does the shift first; a `?:` as the value of a byte element or of
  a chain; `r / 10 % 10` unsigned; `t[i + 1] = r % 10 + 1`.

## Byte stores, far updates and register moves (narrowgen, 2026-12-18)

`narrowgen.py` makes programs that mix signed and unsigned chars, ints and
longs: steps and compound stores used as values, conversions, compares and
`--c >= 0` loops. It no longer steps an `unsigned char` local, because the
original's own register step of one has no wrap (see ORIGINAL-BUGS.md). With
the rules below, 200 seeds at every level and both models (1600 programs) run
right; before them, 1232. All of these were wrong code.

- A byte stored from a byte of the other sign, or from a long or a plain int
  load, and its value used: the value is now converted as the target's type
  (`NOBYTEVAL`, `NOBYTEVALW`, `NOBYTESIGN`; `gl = ts[k] = d`, `return *ps =
  *pu`; gold probes nv1, nv2). The same for a byte in a register
  (`NORVBSIGN`, `NORVRETYPE`; `if ((f = a) == 25)`, f unsigned, a signed;
  gold probe nv13).
- A signed byte's value from an add of two bytes: ADDW and EXT, not ADD
  (`NOSBADD2`; probe nv2 a5, b6).
- `?:` frame slots: the slot for a spilled left side is taken after the left
  is made (`NOSPILLAFTER`); a nested `?:` in an index store takes the slot
  after its own (`NOSPIXNEST`); with several spills about one `?:` the
  innermost's slot is planned first, as codegen takes them (`NOSPILLREV`;
  `(gl & 255) + ((b << 3) - (b ? e : c))` put a long in a word's slot; gold
  probe nv12).
- A parameter dead on entry has no entry copy, so the next one's copy went
  after the first statement (`NOPDEADAT`).
- Far data: a volatile byte operand in an element update (`NOFRMWVOL`); `ts[k]
  -= vs` gained its NEGW (`NOFRMWNEG`); a long operand needing a helper or
  computed is made before the address (`NOFARLHELP`); an abandoned far
  element update gives back its frame slots (`NOIXRMWTN`; the next try
  spilled a long to `@RW3-3`).
- RL1 is the frame pointer's pair: a compare of two computed longs no longer
  puts one in RL1 (`NORL1CMP`); a step through RL-addressed memory whose value
  register would overlap the address is made with frame temporaries
  (`NOFRLOVER`).
- `@RW4+sym` does not exist; the leaf RW4 move keeps `@RW0+d` only for a small
  number (`NOLEAFR4SYM`).
- A signed byte in a register stepped as a value: word step and EXT
  (`NOSBRVSTEP`).
- `ev_past` with a long register address stepped past RW*n*, not past RL*n*
  (`NORLPAST`); with no register left past the address (RL3, RW7) a value
  that overwrites it makes the statement again in the frame (`NOPASTTOP`).
  LARGE `s[k & 3].u ^= ts[k & 7]` read through the wrong address.
- A byte `op=` a long, its value used: made as a long, the byte widened to an
  int and then a long (`NOCVLONG`; LARGE `return gs += d` added d's two
  halves; gold probe nv14).
- The bank pass, keeping a computed left side in RW1 or RW4 while it loads a
  far byte, swaps a subtraction's operands: the NEGW after it is now dropped,
  or one added (`NOBNKSUBNEG`; LARGE `x + (vs - (*ps >> 2))` had the sign
  wrong; probe nv15).
- A far address moved from RL0 to RL2 for its one read is left in RL0 when it
  is read again (a store) before RL0 is set (`NOFBF3ONCE`; LARGE `c = ++*ps`
  stored through RL0 after loading through RL2).

Form differences left (right code, not the original's form): nv1 a6, b4,
b8; nv3 a6; nv6 a3, b1; nv7 a1; nv8; nv10 a2, a4, a6-a8; nv11 a1; nv13 a1-a5
(register choice); nv14 a4-a6; nv15 a1, a2, a4 (bank load placement).

## -O 1 forms: shifts, compares, inline copies (2026-12-18)

- A `?:` whose arms store to the same place, the store moved to the join: the
  statement's `._LINE` goes after the join label as the original writes it
  (`NOXJARML`).
- A variable shift's count made in A and copied to a spare word, then to RW4:
  made in RW4 straight away when that word has no other use (`NOSHCNT4`; ext
  GetError, two functions).
- A local given RW4 (or RW5) when the code uses R0/R1 (R2/R3), the bytes of
  that word: the register check caught the clash and the function was made
  in the frame. The registers are now chosen again with the local moved off
  that word (`NOBYTEBUSY`; `return (t & (1 << i)) ? 1 : 0` in a register
  temporary as the original; gold probe gl3 a2-a5).
- A byte read through a register compared with a byte read through a pointer
  loaded from memory (`f->next < f->p->sz`): the left made first and kept in
  a word, the pointer in the next word but one (`NOCMPBL`; gold probe gl4
  a2, ext appLED LED_START, LED_POS_1-5).
- A register copied to two others before A is loaded again (inline
  parameters passed on: `full(f)` calling `used(f)`): `MOVW RW2, RW1; MOVW
  RW0, RW2`, not through A (`NOPDRR2`; gold probe gl5 push, ext fifo.c
  fifo_push_uint8/16/32).

Left: gl4 a1, a3-a5 (a5 is BHI against BGT, the same result for bytes); gl5
push2 (register choice of an inline parameter).

## Low registers over an if's arms; a global's member kept (2026-12-18)

- A temporary in an if's arm may take the register of a low local set only
  in the else arm: a call in the arm, which jumps over the else, no longer
  stops it (`NOTMPNCARM`; not when the run is in a loop: corpus lcd.c
  lcd_send_text; gold probe gl6, ext global.c build_cmd_b).
- A word member of a global struct by its name, read again after byte stores
  into another global array (`net_buf[44] = tftps.bn >> 8; net_buf[45] =
  tftps.bn;`): kept in a register from the first read (`NOAVOBJ`; ext
  tftps.c tftps_sendack, gold probe gl7 a2, a4). Stores to bit fields, words
  or a union's member still end it (corpus af.c rds_pi_received, kernel.c
  key_poll); a plain global by its name is read again (gl7 a3).

## -O 1 registers and forms, second batch (2026-12-18)

- In a loop, a row scaled by a count in R0 (`MOV R0, #4; LSLW A, R0`) keeps
  the member's displacement, read through a register, as one scaled by
  `LSLW A` steps does (`NOFOLDLSR0`; ext http_server.c
  https_searchsession, gold probe gl8 a1, a4).
- A leaf's only local in RW4 used as a shifted index: a parameter loaded
  plainly into A (`MOV A, @RW3+4`) no longer counts as the parameter read
  that keeps the code's temporary out of RW5 (`NOLEAF1VPLD`; gl8 a2, a3).
- A compare as a value with a byte on the right and a read through a
  computed address on the left: the left kept in a register, the branch
  unsigned for two unsigned bytes (`NOVCMPB`; gl9, gl8 a5, a6); two
  unsigned bytes compared as a value in the general path likewise take an
  unsigned branch (`NOVCMPU`; gl4 a5, BHI not BGT).
- A local in RW0 with the code's own RW0 and RW1 both used in a statement:
  those numbered past the local, RW0's to RW1 and RW1's to RW4, when no
  statement using RW1 has a call and RW1 is not live over a statement's
  end (`NOTSHIFT1`; ext tcp_client_demo.c, tcp_server_demo.c, gold probe
  gl10).
- In a leaf with no loop, a variable multiplied by a constant (a row index)
  is kept low as in a function with calls (`NOMULNOLOOP`; ext udp.c and
  tcp.c socket functions, gl11 a1-a3). The earlier rule's probes (ra*) are
  all loops.
- An operation in place (OR, INC, INCL and the like) through a pointer local
  set only from an element's address at a computed index (`soc =
  &tab[i]`) goes through a copy in the code's own register, made at the
  statement's start (`NORMWCOPY`; not at -K SIZE; gl12 a1, a3-a6, ext
  udp_getsocket). A pointer parameter or one loaded from a global is used
  directly (gl12 a7, a9).
  Wrong code in c4e8620 (public a44ff81), fixed next: the register test
  went by VW number, and a kept global's address shared VW1 with an inlined
  `p`; `used++` was made through a copy put over a live RW4 (ig set g177,
  loops never advanced). Now the register must be that local's alone, set
  only from an address just computed in A, and the statement must use no
  register of the code's own and call nothing.

Left: gl11 a4 (which of two low locals gets RW0); gl12 a2 (`p->b |= v`
through the copy as `OR @RW1+4, A`).

## Chain lines, a leaf switch beside a parameter (2026-12-18)

- In an optimized `||` or `&&` chain of three or more, the statement's line
  is written again before each operand from the third on (NORL3RD; gold
  probe gl14, ext nmtSlave.c proceedNMTstateChange).
- In a leaf function the switch's temporary goes first, in RW4, except when
  the only other registers are parameter stand-ins and a kept global's
  address: then the parameter takes RW4 (NOLEAFSWP; gold probe gl13 a3).
- A `?:` joined at the function's end: no second line after the join label,
  the closing line is written there already (NOXJARMLEND; gold probe gl14 a7).
- A plain copy into a local overwritten in the same block before any read
  (statements between not naming it, no labels) is dropped once its value
  is propagated, so the local is set once and its last value can stay in A
  (NOFWD1DD; ext ethernet.c inNE2000, gold probe gl15 a1-a4). Not when the
  overwrite was folded from a compound or reads what was copied (system.c
  hextoascii).
- In a leaf function, a parameter's stand-in used as an index outside loops,
  a named pointer about and nothing live beside it, is no longer kept low,
  nor does it pull every other local low (NOLEAFIDXP; ext tcp.c
  tcp_getstate, gold probe gl16). Open: gl16 a1/a4, where the original
  gives the pointer RW5 rather than reusing the index's RW4.
- A word set from a value cut to an unsigned byte, then a plain variable
  added with `+=`: one sum kept in A (NOFOLDB; ext ethernet.c
  NE2000DMAInit_position, gold probe gl17 a1, a4). Without the cut the
  original keeps the two statements (gl17 a3). Open: gl17 a2, the sum
  only passed to a call, given RW4 where the original uses RW0.
- `x++` on an unsigned frame byte, the old value used: read, then `INC` in
  place, as for a global (NOPOSTINCF; ext util.c HexToBinD, gold probe
  gl19 a1).
- A register local set from a value with a step after use in it, the
  assignment tested: `NEGW A` before the branch (NOASTEPT; gold probe gl19;
  4 such tests in all the golds against 77 plain ones). Open: gl19 a2, a3
  register order (`ix` and `n`).
- Open: an extern array's element member in a loop, the scaled index kept:
  the original makes the element's address with `MOVEA RW4, @RW0+_sym`
  then `@RW4+off` where we use `@RW0+_sym+off` (gold probe gl18; ext
  Timer.c timerInterrupt); no rule found yet for when it combines.
- A pointer local set to a parameter's own address and read once: that
  address read in its place, the parameter then read from the frame
  directly (NOLCADDRF; ext global.c check_NaN_Inf, gold probe gl20 a1, a4,
  a5). Open: gl20 a3, read twice, where the original keeps the pointer but
  reads the first time from the frame.
- A local set from a volatile read, then a compound with a constant: not
  folded into one sum (NOFOLDVOL); and a register local set from a volatile
  word global, the value unused: `MOVW RWn, _sym` straight (NOVOLRV; ext
  CAN.c onCANTransmit_0, gold probes gl21 a2, gl22 b2, b3). Open: gl21 a1,
  a3 (`TCR &= ~tcr`: the original's own temporary RW1, and `ANDW _TCR, A`
  when `~tcr` is kept), a4 (a volatile read kept in A past such a load),
  gl22 b1 (the non-volatile local dropped altogether).
- `*p++` of a byte pointer kept in the frame: the pointer read into A, read
  through, then `INCW` in place, as for a global pointer (NOFPINC; ext
  crc32.c Crc32Sum, gold probe gl23 a1); and a long index scaled as a long
  at -O 1 too, as at -O 0 (NOLIDXL1). Open: gl23 a1's `XORL` operand
  order (the golds have both orders: 18 element first, 7 kept long first).

- A word stored at a constant near address: the address into the next
  register, stored through it, a constant only at no displacement and a value
  only at one (NOKADDRST); a register local set from such a word: straight
  into it (NOKADDRLD; ext global.c InitProgrammVar, gold probe gl26 a2, a5,
  a6). Open: gl26 a1 (a frame local kept, the address made again).
- Constant ifs in a row: the first one's line only, after the last one's arm
  (NOLITHOLD; gold probes gl27, gl28, gl29, gl30). Open: ext InitProgrammVar
  writes it after the first arm instead; gl31 e1, e3 (a global's store under
  an if dropped when the next statement stores it again).
- An if left with nothing but global stores dropped as overwritten, its test
  reading plainly (no call, volatile, pointer read, division or float): gone,
  line and all, its labels numbered all the same (NOGDSEIF; gold probes gl31
  e1, e3, gl32 g2, g4, g5).
- A long variable masked with a constant, OR or XOR a narrower value widened:
  the masked long first, kept, then the widened value (NOLPROMR2; ext
  global.c InitProgrammVar, gold probe gl33 h4). Open: gl33 h1, h5 (register
  order; a long local kept in registers across a call).
- A register local set from `*p++` of a byte, p in a register or in the
  frame: the byte read to a scratch register, p stepped, the local set from
  the scratch register, A loaded from it again if the value is used
  (NOPINCBRV; ext Terminal.c hextoB, gold probe gl34 k1-k4). Open: gl34
  register order (the pointer's stand-in after the named local).
- A local pushed in its turn as an argument (NOARGVSAVE) also when cast to
  another pointer type (NOARGVCAST; ext SERv2 ser.c main, gold probe gl35
  m1).
- An inlined function not emitted itself: its frame locals' symbols in the
  copies given at offset 0 (NOINLFR0; gold probes gl36, gl37). Open: gl36 m1
  one label fewer in the original; gl37 m4 a second closing line.
- A static's kept address loaded straight into its register (NOCSESADDRD)
  also when a call of a C function comes next, which reads no A
  (NOCSESADDRC; ext FSMv1 appLED.c appLED, gold probe gl39 s1).
- So too when a bit's load comes next, or a load followed by NEG, NOT, ZEXT
  or EXT, which read AL alone (NOCSESADDRB; ext uart.c irq_uart0_rx, whose
  `.g` and local order is still open).
- Word arithmetic local_const leaves on two constants folded for `<<` too
  (NOLCWSHL); an unsigned byte compared with an unsigned byte's constant
  local_const put in: compared unsigned, the constant plain, `MOVN A, #k;
  CMPW A; BC` (NOLCCMPU; ext uart.c putbytehex, gold probe gl40 p1-p3; a
  literal there is compared signed, p5).
- -O 1: a word parameter narrowed to a byte in a loop: the byte read once
  before the loop, kept in a register (NOLHNARROW; gold probe gl40 p4, p6).
- A local set from a volatile read, read once next by a store through a
  plain near pointer variable: carried in A, as the value is made before the
  pointer (NOFLDEREF; gold probe gl42 r1, r3, r5). Open: gl41 q6, q7 (`*ch =
  io` the pointer read after into A in the probe, into a register in ext
  bootloader.c get_ch_).
- Wrong code fixed: a pointer to a function typedef'd `__near` (the
  qualifier on the return type) was taken as far in the medium and large
  code models: 4 bytes of storage and a CALLP, where the function returns
  with RET. Now a word, called with CALL, read straight into RW0 when in
  memory or read through a pointer variable (NOFPRETNEAR; gold probes gl44,
  gl45, at -O 0 and -O 1). A function typedef's own parameters' records take
  the function's near or far, and the typedef's own record its `__near`
  (NOFTDPARAM; gl44).
- With far data the narrowed parameter is not hoisted (the library's memset
  at COMPACT and LARGE reads it each time).
- A byte register local operated on with another register byte local: its
  own word loaded first, the other the operand (NORVOPR; ext smtp_client.c
  smtpc_sendbody, gold probe gl46 s2, s4-s7). Open: gl46 s1's first `j +=
  i` with j known 0 there (the original folds it to `j = i`).
- A register byte local the operand of a commutative operation whose other
  side is computed: `OPW A, RWn` straight (NOBYTERFR); a byte set from a
  call and compared (== or !=) next with a byte local: carried in A
  (NOCMPLOCB), compared as a value with A against the local's register; a
  value compare whose left is carried in A keeps it (it was lost to the
  right before, a path only this new rule reached) (ext D1Ware.c
  DS2482_write_config, gold probe gl47).
- -O 3: a while right after a call statement is guarded, as one first in
  its block (NOWFGCALL; gold probe gl49 d2, d3, d5, d6). The -g closing
  lines of loops ending in a loop or if match at -O 1 and -O 3 (gl48).
- A kept long operated with a near long element at a computed address: the
  kept value first, the element the operand, at -O 1 and up too
  (NOLELRL01; ext crc32.c Crc32Sum, Crc32Sum_Check, gold probe gl50 e1).
  Open: gl50 e2-e4 (a long kept in the frame, not registers).
- A long just stored and pushed next as an argument: pushed from A
  (NOLARGHELD); a float converted to an integer argument, the rest
  constants: converted first, kept in a register, at -O 1 and up too
  (NOARGFRW01) (ext pid.c main, gold probe gl51). Open: pid.c main keeps
  it in RW1, the original RW0 (reused after the address CSE's RW0 dies).
- A float held across a helper call may take the pair of a register that
  held only a static's address, set once and dead by then (NOFTVARADR; ext
  klm.c main with debug inlined).
- A for's step `n--` on a register counter whose body's last statement
  reading n reads it once, as `n - 1`: DECW at that statement, the read the
  register, a byte read as an int narrowed again at the step (ZEXT), no
  step otherwise (NOSTEPMERGE; ext util.c putBIN, putBIN_int, gold probe
  gl53 b1-b4, b6, b8). Not in an address (bootloader.c putdec_ `buf[i-1]`),
  not with a continue or break of the loop; the step made as usual if the
  statement's DECW was not made. Open: b5, b7 (n read again: the original
  keeps n - 1 in RW1 and copies it at the step); -O 3's own form.
- A variable set by a shift by a variable count (in R0 of RW4) is not
  offered RW4/RW5 (NONC45SH); a byte in memory AND/OR/XOR a register byte
  local: the register the operand (NOBYTERV2); a stepped loop whose body
  starts with a plain if and ends in an if with an else: the step's label
  after the body (NOPREPOSTEL; gold probe gl54 l2, l3). Open: gl54 l1
  operand order of `p & n` with n the counter.
- A frame local's own address (a struct's, a scalar's, a parameter's)
  used twice or more outside the loops, or in one loop's body outside its
  inner loops, its first use not in an if's arm: kept in a register, set
  at the first use (NOCSELADDR; ext sync.c sendSYNC, init.c setNodeId,
  gold probes gl55, gl56). Not an element's access (`m.data[0]`:
  nmtSlave.c slaveSendBootUp). Register order (NOCLAORD): outside loops,
  the one live across more calls on every path first (a call in an if's
  arm not counted), a named local on a tie, two such addresses by which
  is set first; with a named long about, RW7 then RW6 (NOCLA67).
  Open: a parameter's stand-in against one (gl55 s5, gl57 t3, t4).
- A long local never read, set from a long call: kept in RL0, its stores
  made (NOCALLKEEPL), in a loop too (NOLRANKUNR; gold probes gl58, gl59).
- A local array's initial copy with a register local in RW0 set before
  and used after: RW0 saved round it (NODECLRW0; setNodeId).
- An unsigned byte register local, widened, against a word in memory: its
  word in A against the memory (NOCMPAB; gold probe gl60). Open: g2 (A
  from a far test not reused in the body), g5 (a word local reloaded).
- A pointer local set once to an automatic local's address, read in no
  loop: the address read in its place, the pointer gone (NOLCADDRL; ext
  sync.c computeSYNC, gold probe gl61 q1-q3, q7). Open: q4 (`p++`, the
  original propagates through it), q6 (`*p` counted as a use of the kept
  address, made in place).
- A long local set and then pushed as a call's last argument: left in A
  (NOFLCALLL; computeSYNC `cob_id`).
- NOCLA67 only with a long never read about (computeSYNC: RW2).
- A near read at a frame local's address plus a register local plus a
  displacement (`m.d[i]`): the displacement in the MOVEA, the register
  added, read through @A (NOFRMIDX; ext bootloader.c
  ServiceBootloadCanStart, gold probe gl62 m2). Open: m1 (a loop's bound
  `m.len` kept in RW1), m3 (an index in the frame: index plus offset into
  RW0 first), m4 (stores to a local array never read dropped).
- A word or byte member of a struct element through any kept row (not
  only an else arm's), nothing read at the row's plain element since it
  was set: the element's address by MOVEA into RW4, the member's offset
  the displacement (NOCSBIXMV; ext Timer.c timerInterrupt, gold probe
  gl63 t1-t3, t6). A named local as the row keeps `@RW0+_sym+k`
  (sdo.c SDOmGR).
- A named pointer local set once to an element's address in a global
  array at a variable index, read twice or more: a call's value stored
  through it, or a long op= (calling nothing) through it, goes through a
  copy of the pointer made just before (NOPCALLST, NOPCALLOPL; ext tcp.c
  tcp_connect, gold probes gl65-gl67). The copy never shares the
  pointer's register; RW1 first, then RW7 across the call, RW4 for an
  op=. Open: tcp_send takes RW4 where gl69 v2 takes RW7.
- The in-place copy rule (NORMWCOPY) leaves out a plain store of a value
  worked from the same place, `p->e = p->e - 1` (NORMWPLAIN; gold probe
  gl68 u8).
- A pointer's weight in the allocator's order: its reads three times
  over, its plain settings (not a `p++`) once (NOPMULDEF; ext udp.c
  udp_close: `soc` set once and stored through once goes after the
  parameter's stand-in).
- A parameter's stand-in and a named pointer local set from it at its
  last read do not share a register (NOPSNAMED; ext tcp.c tcp_getstate).
  Taken over every local, the rule lost 6 ext functions and 40 corpus
  ones. Open: gl70 w1, a leaf's byte parameter stand-in put in RW4 where
  the original uses RW0 next to the pointer in RW1.
- -O 1 loop hoist: a word or byte member of a frame struct whose address
  is only ever dereferenced in the function (never kept, passed on, nor
  taken of a member) is a candidate, like a global struct's; a store to
  any member of it, or through its address, in the loop stops it
  (NOLHLMEM; ext pdo.c PDOmGR, gold probe gl62 m1). A first version
  missed `p = &m.len` before the loop and made wrong code (runtime test
  smg/s6.c n6).
- The frame struct's address may also be taken after the loop, the loop
  inside no other and the function without labels (NOLHLESC); and a store
  through its address in the loop at a constant offset past the member
  (an array after it indexed) does not stop the hoist (NOLHLPAST). Ext
  pdo.c PDOmGR: the loop matches; runtime tests smg/s7.c, s8.c.
- NOPSNAMED leaves out a pointer set from a call's value (the stand-in
  read as an argument): there the original shares the register (mod
  tuner_fm_preset_store, tuner_fm2_preset_tune).
- -O 1 same-test threading: a zero test of a global that branches over a
  jump just after it (`if (g) break;` last in a `while (g)`) is first made
  the opposite branch to the jump's target, so it is not followed to the
  loop's own test (NOSTOVER; gold probe y2e f38).
- Two parameters' stand-ins only read, at equal weight with calls: a
  pointer only passed on (never read or stored through) goes first
  (NOPSTIERO; ext global.c CanSendMsg_R, CanReciveMsg_R, gold probe gl74).
  A pointer read through keeps the old order, pointer after (ext Timer.c
  setTime).
- A named local set once from a call's value and read once, live across
  a call, goes before a byte parameter's read-only stand-in live across
  calls (NOPSXAC; ext D1Ware.c DS2482_write_config, gold probe gl75 k1-k3,
  k5). Taken wider (any named local across a call), or with a word
  stand-in (corpus af_switch_to), it loses many.
- A nested loop's hoisted row (`.lh` set in the outer loop from a named
  counter) weighs just under that counter (NOLHSRC); and the RW4/RW5 pair
  moved down keeps RW4's local first when it is read in a deeper loop than
  RW5's, even when RW5's run covers it (NOP54DEEP). Ext nmtMaster.c
  initCANopenMaster, gold probe gl76 (a3, a word array, still open).
- An index temporary outside calls (`buf[n++] = c`), next to a kept
  global's address that is not yet placed: RW4/RW5 first, so the address
  can take a low register. The element's address is then made with
  `MOVW A, #sym ; ADDW RW4, A` rather than MOVEA (NOIXGADDR; ext Terminal.c
  build_cmd; runtime test smg s9).
- Wrong code fixed (-O 3 and up, in every earlier build): each copy of an
  unrolled loop took fresh ?: temporaries past the ones planned for the
  function. Past the end of the plan a word slot fell at @RW3+-3, over the
  next one at -2. Every copy now reuses the first copy's slots; each such
  temporary lives only within its statement (NOUNRTMP; runtime tests smg
  s9, s10; the old binary made 20 odd-offset stores on s10).
- Wrong code fixed (-O 1 and up, in every earlier build): `if (c) return 1;
  else return 0;` was made `return c`, so `if (s & 2) return 1;` returned 2.
  A condition that is not already 0 or 1 (not a comparison, `!`, `&&` or
  `||`) is now tested against 0, as the original does (NOIFVNE; gold probe
  gl79, at -O 0/1/3/4; runtime test smg s11, where the old binary got 2/8
  right). With it, ext D1Ware.c OWReset.
- A post-increment or post-decrement used as a value inside `&&` or `||`
  (`while ((s & 1) && (p++ < 200))`) also counts its old value's copy in
  the register weights (NOPOSTVAL; gold probe gl78 o1-o3; o5, a plain
  loop test, still open). Applied more widely, it lost bootloader.c
  puts_count and corpus climate.
- In a leaf function, a loop's local that indexes a store to a struct
  element's member is kept low (RW0) when that element is also read in
  another statement (`if (tab[i].free == 1) { tab[i].free = 0; return i; }`).
  A store alone (`tab[i].free = 0` for every i) keeps the leaf order
  (NOLEAFIXST; ext timers.c get_timer, gold probes gl80, gl81 f1, f4, f7).
  gl81 f2 (`return tab[i].x` read as `ADDW A, #_tab+5 ; MOV A, @A`) is
  still open.
- An if's arm in a loop that never falls through (it returns or breaks)
  counts as outside the loop for the displacement fold: `return tab[i].x`
  there is `ADDW A, #_tab+5 ; MOV A, @A` (NOFOLDEXIT; gold probes gl81 f2,
  gl82 h2, h4, h5; runtime test smg s13). gl82 h3 (the row kept for a call
  argument) and h6 are still open.
- Open (gold probes gl83, gl84; ext pdo.c PDOmGR): a named local not live
  over a call, set after a loop's counter is done, does not take the
  counter's register (RW0) but RW1. The loop's own address temporary also
  sits in RW1 (`MOVEA RW1, @RW0+_pvar`). Across a call (gl84 n6) it does
  share RW0. Forcing the interference alone (tried as NOLOOPSHNC) moves the
  local but leaves the temporary in RW4.
- A kept scaled index made in an if's test also covers a nested if that is
  the then arm's only statement: that if's test, and its own arm's leading
  statements when that arm has no jump. One such nested test is enough
  (NOCSBNEST; ext http_server.c https_bindsession, gold probe gl85 b1, b2,
  b4; runtime test smg s14). With more statements after the nested if, the
  original keeps no index (corpus timer_set). gl85 b3 (`&&` in the test)
  is still open.
- A 2-D array's element at two scaled indexes never written, reached twice
  or more: the two scaled indexes' sum is kept, built in place (`MOVW RW0, A
  ... ADDW RW0, A`; NO2DIX; ext sdo.c getSDOerror, gold probe gl86 g2-g5).
- A long member at a kept index, pushed as a call's argument: its address
  is made first, `MOVEA RW1, @RW0+_tab+4 ; MOVL A, @RW1` (NOLMADDR; gold
  probes gl86, gl87 k1). As an operand elsewhere it is read in place
  (`CMPL A, @RW1+_https+2`, ext https_loadbuffer). Still open: gl87 k2 (the
  index's own register reused at its last read), k3, k4 (the member's
  offset folded into the kept sum), gl86 g1 (a struct returned). Runtime
  test smg s15 (MEDIUM).
- Fixed, -model LARGE (in all earlier builds):
  - A long op= through an address in a long register made `ADDL A, @RL2 ;
    MOVL @RL2, A`, which does not assemble (`@RLi+disp8` is MOV and MOVW
    only). Now the bank goes into ADB (`ADDL A, ADB:@RW4`), or the two
    words are stored with MOVW and SWAPW (NOFARRLL; gold probe gl88 k5).
  - A displaced member op= at an indexed element kept a 16-bit `#_tab` in
    RW0 and went through DTB: wrong code when the array is outside DTB's
    bank. Not done with far data now (NOFARSHRMW; gl88 k6).
  - The kept long row (cse_lrow) was set in a call's first argument but
    read in a later one, which is pushed first. That read RL0 before it was
    set: wrong code (smg s15 g1, gold probe gl90). set_flow now walks
    arguments last first, and the set moves to the first use reached
    (NOSFREV). Runtime tests smg s15 and s16. Master failed 3 of 8 builds
    on s16.
  - Still open: gl88 and gl90 differ from the original in register choice
    and in where the row constant is folded.
- With far data, an indexed element's member offset was added to a long
  index with `MOVN A, #d ; ADDW A`, which loses the high word (ix_prologue).
  It is now `ADDL A, #d` (NOIXLDISP). Only reachable once NOFARSHRMW sends
  these op= to the indexed path: ng2 failed 34 of 1600 before the fix.
  Runtime test smg s17.
- `__io` externs and defined `__io` variables are listed together in
  declaration order. An extern is a bare `.GLOBAL` at its place, in the IO
  section once a defined one has opened it (NOIOXORD; gold probe gl91).
- Open: in a file with any inline asm (`#pragma asm` or `__asm`), the
  original lays out `._LINE` differently around empty-bodied loops (ext
  bootloader putch_, gold probes gl98 vs gl99, the same code without the
  asm block). For a bit-test loop it has 3 lines before the branch and 1
  after, against 2 and 2; for a compare loop, one fewer on each side. Our
  layout matches the original only for files without asm. Probe flavour
  O1B in fp.py adds `-T p,-B`, the ext runs' `//` comment option.
- A struct returned, optimised: as at -O 0 (NORETSA), a computed source
  address goes into RW0 first, then the caller's buffer address. A single
  MOVEA from a register index goes into that register, dead after
  (`MOVEA RW0, @RW0+_tab`; NORETSAO; gold probe gl100 r1-r9, ext sdo.c
  getSDOerror, gl86 g1). Runtime test smg s18.
  This also fixes wrong code in all earlier builds (MEDIUM, -O 1 and up).
  The buffer's address was loaded into A first, and the source address
  built after it. When that took two loads (`tab[i + j]`, or a 10-byte
  stride's `MOVN A, #10 ; MOV A, @RW3+6`), the second push lost the buffer
  address from AH, so MOVSI copied to a wrong place. Master fails s18 at
  -O 1, -O 3 and -K SIZE.
- A local's constant, or a copy of another plain local, forwarded into its
  next op= or `j = j op x` (Add, Or, Xor, Mul) when only expression
  statements come between: `j = 5; i = get(); j += i;` becomes `i = get();
  j = i + 5;`. The store is dropped and its line kept. The local still
  counts as across a call when one came between (NOKOPASS, NOKOPCOPY,
  NOKOPPLAIN, NOKOPAC; gold probe gl101 k3, k5, k8). Not with a constant
  right-hand side: corpus tuner.c `x = 0xE0; x |= 0x12;` keeps both.
  Open: k2 and k7, where i is weighted 2 against the original's 3 because
  its set merges into the next statement; and k1 (ext smtp_client.c
  smtpc_sendbody), where the original forwards across an `if (..)
  return;` but keeps the store. Runtime test smg s19.
- Open: a local set from a call just after a loop is not given the loop
  counter's register by the original (gold probe gl102 p2, p7: res in RW1
  beside i in RW0; ext pdo.c PDOmGR has RW4). Making loop locals interfere
  with every later local lost 15 corpus functions. Restricting it to a set
  from a call right after the loop still lost lcd.c lcd_send_text and
  lcd_send_seg_b, and gained nothing in ext. Also open there: a byte loop
  counter against an int parameter (gl102 p5-p7) is tested `MOVW A, RW0 ;
  CMPW A, @RW3+6 ; BLT` by the original. Fixed: NOCMPAV now takes an
  unsigned byte local in a register, widened, as it takes a word
  (NOCMPAVB; p6 matches).
- Open: ext util.c putBIN_lword. The original keeps a named long set from
  `1 << (n - 1)` and read in the next test in RL2 (NOLONGRANK sends it to
  the frame), and loads the byte count through A (`MOVW A, RW0 ; MOVW
  RW4, A`), where NOPCOMP uses `MOVW RW4, RW0`. Giving it RL2 when only
  rank sent it to the frame, with no call while it lives, drifted labels
  all over corpus af.c (67 functions). Loading the count through A when a
  constant is shifted lost ext set_boxmask_0/1. Both were reverted.
- -O 1: a local never read whose set is a volatile read converted to its
  type (`int c = RDR0;`, a byte register into an int) loses the store: the
  read is done alone and the local is listed unused (`A, 0`). A set needing
  no conversion keeps the local in a register (NOUNRDVOL; gold probes gl104
  u3, gl106 d1-d9).
- -O 1: storing a volatile io variable through a pointer in the frame
  loads the value first, then the pointer into A (`MOV @AL, AH`); only a
  non-volatile io value takes the pointer into a register first
  (NOIOADDRV; gold probes gl107, gl108). In a leaf function with such a
  store, a lone named local goes low (RW0), the pointer into the next
  register (NOIOADDRLOW; gold probes gl109, gl110 h1, h2, h5; ext
  bootloader get_ch_). Open: gl110 h6, two locals with it (c RW5, e RW1).
- -O 1: a named long (a far code pointer too) does not share RL0 with a
  pointer parameter's stand-in set on entry in RW0/RW1, though they never
  meet: RL2 when it is free and the long is kept over no call (NOLPSTAND;
  gold probe gl111 s1, ext bootloader ServiceBootloadCan). Runtime test smg
  s20. Open: gl111 s3, the stand-in made at its use (RW0) where we keep it
  in RW4.
- -O 1: a float argument converted to a word and held while later
  arguments are pushed (NOARGFRW0's RW0) shares the register of a kept
  value whose last mention is before it, nothing jumping back over that
  value's run (NOTMPAFTER; gold probe gl112, ext pid.c main). Sharing any
  temporary so lost corpus functions (key_read, u0_dispatch and 8 more):
  the original does not do it in general. Runtime test smg s21.
- -O 1: a known constant forwarded into a later op= also past an `if (c)
  return;` not mentioning the local; the store is then kept (NOKOPIFRET;
  gold probe gl101 k1, ext smtp_client.c smtpc_sendbody). A byte local
  copied into one of the other signedness is not put in its reads' place
  (NOSGNCOPY; gold probe gl113).
- Wrong code fixed (MEDIUM and LARGE, -O 1 and up, all earlier builds): a
  signed byte copied into an unsigned byte local (or the other way round)
  was not re-extended, so a later word read of it saw the old sign:
  - `i = sc(); j = i;`, i dead and carried in A (NOREGSGN);
  - `j = sc(); return j;`, the call's value left in A (NOINASGN);
  - `j = i;` with both locals sharing one register: the copy dropped
    (NOSAMECPSGN).
  Runtime test smg s22.
- -O 1: a store to a static array before a loop does not keep the loop's
  first test, as a store to a static scalar does (NOBLKLIA; gold probes
  gl116 e7, gl115 w2).
- -O 1: jumps to a jump are threaded in an inlined copy too: its labels,
  numbered from 1 000 000 until placed, are not "a value's own label"
  (NOTHRINL; gold probe gl119 m2, ext DIOv1 dio.c main). Open: the
  copy's labels themselves. In the original an inner if in the outer
  if's then-arm is numbered before the outer if (gl119 m2: 54 inner,
  56 outer, 58 the else-arm's inner, 60 the shared tail), where a
  function's own body is numbered outer first (d1).
- Open: a kept static array's address (gl117): the original keeps it for
  3 stores and 2 indexed loop reads, 4+1, or 5 stores, but not 3+1, 2+3,
  4 alone or 0+3. Parameter stand-ins compete for the same registers, so
  no weight rule fits yet.
- -O 1: with a call in a later argument, a byte parameter (or a common
  value kept for one, in a register the callee keeps) is pushed in its
  turn, not saved first, as a word local is (NOARGVBYTE; gold probe gl120
  c1, c2, ext can.c CAN_ConfigMsgBox). Runtime test smg s24. Open: gl120
  c3, the original stepping the loop variable to `i + 1` (INCW at the top).
- -O 1: a volatile (or io) word variable on the left of a commutative
  operation whose right is worked out: the variable read first into a
  register, the right made in A, then the operation with that register
  (NOVOLLFIRST; gold probe gl121 r1-r3, r6). Open: gl121's one-line
  `continue` has one line marker fewer in the original.
- Open: gl122 (ext CAN.c onCANReceive_0). A volatile member `RCR & tab[box]`:
  the original reads the member into RW4 first, then sets the kept scaled
  index (box*2, RW0) and does `MOVW A, RW4 ; ANDW A, @RW0+_tab`. Our kept
  index is set at the statement's start, before the read. With a call in
  the loop it also keeps the index in RW0 (box in RW1), where ours takes
  RW7 (NOCSB67) and cannot use `@RW7+_tab`.
- -O 1: a named word or byte local set once and read once, not kept over a
  call nor carried round a loop, live through a straight statement (depth
  0, no call) that does not mention it: no register shared with a local
  carried round a loop (named, a kept parameter `.cse`, a loop count `.lc`
  or limit `.lh`) (NOSPANSHR; gold probes gl124 p1, gl125 q1, q6, gl126
  r2-r4, r6-r8, ext pdo.c PDOmGR). Open: the same with a local kept over a
  call but in no loop (gl126 r5, r9); widening to that lost corpus
  functions (ebus_post shares a parameter copy kept over a call), as did
  ranges with several settings or readings (clk_catch_up, key2_event) and
  longs (key_event). gl124 p3: a loop's codegen temporary may take the
  register of a local first set after the loop; ours never shares a
  temporary with a local's register.
- -O 1: a signed word register local set to a constant from -128 to -1:
  `MOVX A, #k ; MOVW RWn, A`, not a word immediate (NORVNEGK; gold probes
  gl127, l79q, l79r; an unsigned 0xFFFF stays `MOVW RWn, #65535`, ext
  udp.c).
- -O 1: a near pointer local set from a variable, then a computed word
  offset added or taken (`t = p; t += k;`): one sum, `t = p + k`, and,
  unlike the integer fold (NOFOLDKEEP), carried in A when read next
  (NOFOLDPTR; gold probes gl127 b3, gl128 c1, c6). Open (ext system.c
  bufsearch): a frame local read in two statements in a row kept in RW4
  (`target += position; i = position;`); a register copy of a parameter
  left in A as well (`MOVW A, RW0`) where the original does not; the
  continue label placed after the loop's closing lines.
- A parameter loaded into its register with an immediate stored to memory
  next, then moves not touching A, then A loaded: straight from the frame,
  no `MOVW A, RWn` after (NOPDIMM; ext system.c bufsearch).
- Open: gl131 (ext bootloader.c _strlen). A leaf whose loop tests
  `*(p++)` (the copy in RW4): the original puts the pointer's stand-in in
  RW5 and the counter in RW1, the stand-in first though lighter. Taking
  NOPSTEPLAST to equal weight only lost ext system.c strlen and six
  corpus functions; a [5, 1, 2, 0, 6, 7] list for such leaves lost the
  four ethernet.c NE2000 copy loops.
- -O 1 and up: a word member of a static or global structure op= a value
  with a call in it (|, +, &, ^): the member read first into a temporary
  (`.mo`) kept over the call, `MOVW RWn, mem ; CALLP ; ORW A, RWn ; MOVW
  mem, A`. The temporary shares no other local's register, as the code's
  own temporaries do not, but such temporaries share one with each other
  (NOMOPCALL; gold probe gl132 m1, m2, m4, m5, ext ethernet.c
  NE2000ReceiveFrame). With it: a word just stored, read back into a
  register right before a call or a constant load into A, read from
  memory, not copied from A (NORLMEMREG, NORLMEMREGA); a call's byte made
  a word and shifted left by 8, ZEXT before the SWAP at -O 1 as at -O 0
  (NOSHL8CALL; a byte returned is zero-extended all the same, so not wrong
  code); an if's then arm stepping a member the test read, the else only
  returning a constant or nothing: the value kept from the test as with no
  else (NOCSEIFTR; gold probe gl132 m6). Runtime test smg s26.
- Open: gl133 (ext ip.c ip_checksum). A byte local the right operand of
  byte sums and compares, in a leaf: the original gives it RW2 (NOOPRW1
  gives RW1) and uses it straight (`ADDW A, RW2`, `CMPW A, RW2`); taking
  bytes out of NOOPRW1 lost corpus md_scroll. gl133 k2, k3: `(x = x + b)
  < b` kept in RW5, compared the other way round (`CMPW A, RW5 ; BLS`).
- Open: gl135 (ext tcp.c tcp_send). t2: `if (d + 20 > p->m) { if (p->m >
  20) ...` the original keeps p->m in RW5 from the first test for the
  second (ours a .ct in RW1, sum kept in RW4 first); tcp_send's blen read
  from the frame each time (no stand-in) where gl135 t1, much the same,
  has one; `soc->send_mtu - 20` after `soc->send_mtu > 20` taken from A.
- WRONG CODE fixed (from 8051356, public c226e5c on, -O 1 and up): a
  local's constant or copy forwarded into its next op= past a statement
  storing the local again without reading it: `x = 5; g = a; x = 7; x +=
  a` gave 5 + a, `v0 = v1; v0 = 0; v0 += v1` gave v1 + v1. A store to the
  local now ends the search. Found by the signedness program generator
  (sgngen.py seed 60, 97); runtime test smg s27.
- WRONG CODE fixed (-O 1 and up): a byte register local set from a word
  local kept in A (`v1 = sc(); v2 = v1;`): A stored whole, its high byte
  given to the byte local (read whole later). Narrowed as from a register
  (NOINANARROW; sgngen seed 166).
- WRONG CODE fixed (-O 1 and up, from 663d364): a reload of A after a
  label reached only by a branch on its compare was dropped, then the next
  identical load too (`v1 = v0; v1 += v0;` after `if (v0 == 0) return`):
  ADDW A added the old AH. The load is kept when the next operation reads
  AH (NORLLABAH; sgngen seed 204). Runtime test smg s28.
- WRONG CODE fixed (-O 1 and up): a byte register local read as a byte of
  the other sign (`UC b; SC e; b = a; e = b;` with b's register read for
  e): the word taken as it was, extended as b's type; now extended again
  as the cast's (NORVRETYPE). And a chain of byte casts with ends alike
  and the other sign between (`e = b = a` folded to `(SC)(UC)a`): read as
  the outer type (NOBYTECHAIN). narrowgen seed 9004.
- Did not assemble (-O 1 and up): a byte register local less a value,
  `e = e - x` gave `SUB RW0, A` and `e = e - 1` gave `DEC RW0` (no byte
  form names a word register). Computed in A and stored as the original
  does (NORVSUB1; gold probe gl136 t2, t4-t6; narrowgen seed 9058). Open:
  gl136 t1 (the original subtracts the kept right side, `MOVW A, RW0 ;
  SUBW A, RW1`; ours NEGW), t7 (`e = e + 1` on an unsigned char register:
  the original's INCW without a wrap, original bug 12; ours wraps).
  Runtime test smg s29.
- WRONG CODE fixed: a reload of A dropped before an extension when the
  operation after it reads AH (`MOVW RW1, A ; EXT ; ADDW A`, a stale AH
  added) (NORLEXTAH; sgngen seed 9103; came with NORVRETYPE's EXT).
- WRONG CODE fixed (LARGE, -O 1 and up): a far array element stored from
  another far array element, the destination's address setting what the
  source's index reads (`tl[j] = ti[i] = tb[i]`, (long)i kept): the source
  index was read first, before it was set. Not taken that way when the
  destination sets what the index reads (NOFRIDXSET; callgen seed 9072).
- WRONG CODE fixed (-O 1 and up, seen at -O 3): ?: frame temporaries made
  in another order than planned took slots of the wrong size, a long in
  the word slot at @RW3+-2 over the saved frame pointer (the function
  returned to the wrong place). A later planned slot of the value's size
  is swapped in (NOCTSIZE; narrowgen seed 9087). Gold probe gl137 (-O 3)
  open: the original hoists more of the unrolled loop into its frame.
  Runtime test smg s30.
- NOCTSIZE at every level: -O 0 had it too (a long ?: value in the word
  slot at @RW3+-2, the caller's frame overwritten; narrowgen seed 9185).
  Only among the ?: temporaries (temp_nct), not the double or pinned ones
  after them. Runtime test smg s31.
- Did not assemble (-O 0 seen): a short branch over instructions taken
  for fewer bytes than they are. Measured with our assembler and sized:
  `ADD/SUB/AND/OR/XOR ear, A` and the word forms, the family's size
  (NOSZFAMST; `ADD @RW3+-7, A` 3 bytes, taken for 2); a symbol's
  displacement as 16 bits (NOSZSYMD16; `MOVEA A, @RW0+_tb` 4, taken for
  2); a bank prefix before a symbol's address one byte more (NOBNKDSZ;
  `ADD A, ADB:_g` 5, taken for 2). volgen seed 9142; runtime test smg s32.
- WRONG CODE fixed (-O 1 and up): a byte register local set through a
  byte of the other sign. `UC f; f = gs = -120;` (gs signed): the chain
  split into two stores of the same constant, f's register given -120
  sign-extended; the constant is now taken as f's type (NOCHAINKSGN). And
  `f = gs = gi`: the value in A extended as gs's type, stored to f's word
  unchanged; now extended as f's (NORVBSIGN, with NOREGSGN). narrowgen
  seed 9252; runtime test smg s33.
- WRONG CODE fixed (-O 1): an if comparing a ?: made a byte with a
  constant, `if ((f = (n ? gs : gi)) > 25)` with f an unsigned char (dead
  after): the ?: put through a register temporary (NOCONDIF) with the
  byte's cast dropped, the word compared. The narrowing cast kept around
  the temporary (NOCONDIFNAR; narrowgen seed 9369; runtime test smg s34).
- -O 1 up, -g: a switch case's `break` right after an if/else whose else
  does not fall out (returns) and whose then arm does: the break's
  `._LINE` not written, nor the next case's (NOIFRBRK; probe gl138 k1,
  ext opentcp tcp_close). Open: gl138 k3, the same with no default, where
  the original keeps a separate join and jump for the then arm.
- -O 1 up, -g: a constant cast to void as a statement (`(void)0`, the
  FSM macros' `(T_void)NULL`, va_end) keeps its `._LINE`, as a written
  `;` (NOVOIDKLN; probe gl139, ext MXenZen appLED LED_START); and a store
  `n = f(..)` is forwarded to its use past such empty statements as it is
  to the very next one (NOFWDEMPTY; probe gl140: printf's `n = _doprnt(..);
  va_end(ap); return n;` and the same with a written `;`, which was
  wrong before too).
- WRONG CODE fixed (-O 1 up): a byte function returning a word narrowed
  to the byte of the other sign, `INT8 f(int found) { return
  (UINT8)found; }`: the value zero-extended, not sign-extended as the
  return type, and callers do not extend again (f(255) gave 255). Now
  extended as the return type (NOBYTESIGNW; ext opentcp arp.c arp_alloc,
  gold probe gl142 r2; runtime test smg s35). Open: gl142 r1/r3 (loop
  layout, `at[nx].type` through a register).
- WRONG CODE fixed (-O 1 up, LARGE): a kept long row value with no
  register (.lc, `(long)i` for tb[i]) is laid over the ?: temporaries'
  space (NOLCOVER); live across a statement with a ?: it was written over
  by that statement's spilled left side ((long)(i+1)), and a later tb[i]
  read tb[i+1]. Now past the temporaries when live across one (NOLCOVLIVE;
  callgen seed 9508, runtime test smg s36). The original keeps .lc in RL0
  there (gold probe gl143 O1L, still differs: our parameters take RW0/RW1).
- -O 1 up: in a loop, a member at a displacement of an element indexed by
  a value from memory (`at[gn].type`, `at[gi].type`): the element's
  address kept in a register, read at the displacement, as for a register
  index (NOFOLDMIDX); in a leaf with one local in RW4, that register RW5
  (NOLEAF1VM); a loop's test counts as in the loop (NOFOLDLTEST). Gold
  probes gl144 (all match O1/O3/O4), gl145. A loop whose first statement
  is an if whose arm is a block of two or more ending in a return: no
  step label taken first, as with one ending in a break (NOPRERET2; gl145
  b8). Open: gl145 O3 (.g address, unrolling).
- WRONG CODE fixed (-O 3): a register reloaded into A for a zero test
  past a bit test's branch, `MOVW RW7, A; BBS g:0, L; MOVW A, RW7; BEQ`:
  the reload dropped as A unchanged, but BBS sets the zero flag, so BEQ
  tested the bit. Kept when a conditional branch reads the flags next
  (NORLBBFLAG; loopgen seed 7015 MEDIUM -O 3, runtime test smg s37).
- -O 3 labels: an if whose then arm falls out and whose else leaves
  (returns) numbers its end before the else only outside a loop
  (NOELASTLOOP; gold probe gl147 e1-e3, e5; ext Terminal.c hextoB; the
  mod's rpt_send_queued, not in a loop, keeps the rule).
- Open (-O 3 labels): a switch case holding a loop takes two labels
  more before the case's own label and two before the exit's (gold probe
  gl148 h1-h3; h4, no loop, matches; ext opentcp tcp client/server demo
  event listeners). In the late pass's case numbering, not found yet.
- Did not assemble (-O 1 up): a byte register local's `e = e ^ k`, k a
  known constant (`UC f = 56; e = e ^ f`), made the byte form against the
  word register, `XOR RW1, A`. A byte register local is now computed and
  stored in all of the byte read-modify-write shortcuts (NORVRMW1;
  narrowgen seed 9732; runtime tests smg s38, s39).
- WRONG CODE fixed (-O 1 up): a local set from a plain volatile read
  and kept in A for its one use next, `x = vg; return (x + 2 + k)`: the
  store dropped left `vg;`, a read for nothing, which goes to RW0, so the
  use took A's stale value. The read is now left as a value, into A
  (NOVOLINA; callgen seed 9742, runtime test smg s40).
- WRONG CODE fixed (-O 0): `((a ? d : ts[k]) & 63) * ((gs += a) & 15) -
  ((ts[k] << 3) & (m ? k : a))`, a long: the multiply made its right
  first and the subtraction kept its left in RL0 over the ?:s, so the ?:
  temporaries were taken out of their planned order and the long one
  landed in a word slot at @RW3+-2, over the saved frame pointer (the
  program ran away). As Softune: a long multiply's left first when it
  holds a ?: or the right has a side effect (NOMULLFIRST); a long less
  arithmetic over a ?: spills its left to a planned slot, the right into
  RL0 (NOCSUBSPL); a load with no ?: is a leaf of that arithmetic
  (NOCONDARITHLD). Gold probes gl150, gl151 (m6, m7, m9 still differ:
  a long op= kept in RL2 in a long multiply, a long add over a ?:).
  narrowgen seed 9703; runtime test smg s41.
- The same at -O 1 up (n9703 at -O 3, the program ran on past main's
  return): a long multiply's left first there too (NOMULLFIRST1), and a
  long + - & | ^ with a ?: on both sides makes its left first, kept in
  RL0 (NOLCONDBOTH). Softune keeps such ?: values in registers with no
  temporary at all (gold probes gl150, gl151 at O1/O3): not done.
  Runtime test smg s42.
- WRONG CODE fixed (LARGE, -O 1 up): `f = ...; *pu = f & 2047;`, f kept
  in A for its one use, pu a far pointer: the store's address was made
  in A first, over f, and the pointer's low byte stored. The rule that
  the value of a store through a pointer variable comes first held only
  for near pointers but asked the pointer's size of the default (near)
  model (NOFLDEREFFAR). Also the loop passes' far-data flag is now set
  before the first function of a file (NOFDEARLY; it was near data
  there). narrowgen seed 9780; runtime test smg s43.
- WRONG CODE fixed (LARGE, all levels): `s[k & 3].u &= (d - a)`, d a
  long: the element op= path put the array's base and index in RW0, RW1
  and then made the long operand through RL0, over them. A long operand
  now goes the general way (NOELEMLONG). Gold (probe gl152) makes a
  byte op= a long in LARGE as a long operation (`MOVL RL0, A; MOV A,
  byte; EXTW; ANDL A, RL0`); ours still uses the byte op on memory
  there, which is right but not Softune's. narrowgen seed 9777; runtime
  test smg s44.
- -O 3 up (and -K SIZE): `if (inlined_test(p)) return ..;` then plain
  statements: a member of p read in the inlined test and after is kept
  in a register from the test (NOPMEMIF), the inlined value no longer
  stopping it there (NOPMIFINL; at -O 1 Softune does not). Gold probe
  gl153 p1, p2; ext fifo.c fifo_push_* (+4 at -O 3, -O 4, -K SIZE,
  -K SPEED).
- -O 3 up (and -K SIZE): `j = 0; ..; if (t) return; ..; j += i`: the
  op= made `j = i` and the first store dropped as well (it is kept at
  -O 1) (NOKOPIFRET3; gold probe gl155 q1, ext smtp_client.c
  smtpc_sendbody). Still open in gl155: q2 (a byte local's ZEXT),
  q3 (branch order), q4 (`return 1` in the if; j dropped entirely).
- -O 4 and -K SIZE: a pointer set to a static's address is put in as
  the base of a variable index too (`q = &at[0]; for (..) q->hw[i] =
  ..` -> MOVEA RW4, @RW1+_at); its reads there still weigh for its
  register, as Softune's allocation shows (NOLCADDRIX4; gold probe
  gl156 m2, ext arp.c arp_init at -K SIZE; at -O 4 only the ._LINE
  placement seen at -O 3 is left). gl156 m1 (PDOmGR: RW1 for the
  destination at -O 4/-K SIZE) is open.
- -O 4 and -K SIZE: a scratch temporary put in a low local's register
  that local first sets later, even with a call before that setting and
  the code's own temporary in that register in the run (both shifted
  up: RW0's to RW1, RW1's to RW4) (NOTMPVARNC4; ext pdo.c PDOmGR, gold
  probe gl156 m3; a lone temporary keeps the bar: corpus isr.c
  tick_isr, lcd.c lcd_send_seg_b).
- Open: gold probe gl157 p2, p3, p5 (leaf function, pointer parameter
  kept for @RWn+d, one plain local): gold gives the local RW0 and the
  pointer RW1; ours the local RW4. Starting such a local at RW0/RW1
  (tried as XLEAFD0) fixed the probe but lost ext fifo.c push/pull
  functions with a second local or an inlined parameter copy.
- -O 3 and up: a for loop's copied entry test takes the constants plain
  locals were set to just before the loop (statements `x = k;` and
  declarations with constant values, back to the first other
  statement), not only its own setting's; a float's too, left
  unfolded (NOGUPREVK; ext appLED.c getNoteFrequency, gold probe gl158
  q1-q3; q4, a long local's register, open).
- Leaf function, two locals, a pointer parameter's stand-in stepped only
  by `*(p++)` in tests (read from a copy in RW4): placed as a read-only
  one, RW5 then RW4, the other local RW1 then RW0 (NOPSTLPOST; ext
  bootloader.c _strlen, gold probe gl160 s1, s2; a statement's
  `x = *p++` steps in place and stays low, ethernet.c
  outNE2000againbuf; s3, `*p; p++`, open).
- Far data: the bank-load check now compares the value a function
  returns when its code ends before the epilogue (NOBCHKRET). Wrong
  code before: `gs ^ (*pu | a)` in the large model put `MOV A, #bnksym
  _gs; MOV ADB, A` between the load of `a` and the load of `*pu`, which
  moves A's low word to AH for the ORW, so `a` was lost (mixg n9899;
  runtime test smg s46). Caught now, the banks placed plainly there.
- -O 0: a long + - & | ^ whose two sides both hold a ?: evaluates the
  left first, as above -O 1 (into RL0; into RL2 when RL0 is held, for
  the commutative ones) (NOLCONDBOTH0). Wrong code before: in
  `tu[k & 7] = gu = ((k - 31) ? x : y) ^ (a - (gi ? d : *ps))` the right
  went first, the spill of `a` planned after its own ?: took the slot
  the left's long ?: was given, the two overlapping (mixg n9887, medium
  model; runtime test smg s47; gold probe gl161 shows Softune's other
  frame layout at -O 0, not matched).
- A parameter's stand-in live across calls, read in loops only by its
  own `x--` test: not put before a named local that is not (NOPXPD; ext
  system.c atoi `while (buflen--)`, +1 at -O 1 and -K SIZE).
- -O 4 and -K SIZE: `*p++` of a plain byte tested, p a register pointer:
  `MOV A, @RWn ; INCW RWn ; NEGW A`, p stepped in place rather than
  through a copy in RW4; such a pointer is no longer put after the
  locals (NOPSTEPLAST) or kept out of RW0 (NOPSTLPOST) at these levels
  (NOPINCTST; ext bootloader.c _strlen, gold probe gl160 s1, s2; +1
  exact at -O 4 and -K SPEED, +2 at -K SIZE).
- Fixed wrong code, large model: a far pointer's `*p++` tested ended
  with INCL, and the branch read INCL's flags, so `while (*p++)` never
  ended; INCL/DECL now count as a step for the test, which gets NEGW
  (NOINCLFL). And a far pointer stepped down by a computed step took
  the pointer from the step, `MOVN A, #1 ; ZEXTW ; SUBL A, RL0`; now
  `MOVL A, RL0 ; SUBL A, #n` (NOFPDECSUB; `while (*q--)` at -O 0, `*d--
  = *p++` of words). Runtime test smg s48; master failed it in all
  large-model builds. The original's form for these is not probed.
- Fixed wrong data: a structure's bitfields initialized are written byte
  by byte, each field's value in place, up to the byte after the last
  bit; a byte member after them in the same unit, and a second field,
  kept (NOBFBYTES). Before, the first field was written as its unit's
  type and any member starting inside that unit dropped: `{ unsigned a
  : 5; char c; } = { 31, 27 }` lost the 27, `{ a : 3; b : 2; }` lost b
  (gold probes gl162, gl163, all forms match: `.DATA.B` per byte, padding
  `.DATA.B 0`, a partial list the whole run then zeros).
- Fixed wrong code (all levels): a structure local initialized from
  another, `struct S t = a[2];` or `= *p` or `= g`, evaluated the
  source's address and copied nothing; now copied as an assignment is
  (NODECLSCOPY; gold probe gl164 matches at -O 0, 1, 4, -K SIZE).
  Found by the new random generator mrc-float-kit/structgen.py (smg s49,
  s50); mrc-float-kit/ptrgen.py (pointer stepping) found nothing more.
- Fixed wrong code, bitfield stores (gold probes gl165, gl166 match at
  -O 0): `a[i].f = x` with f in the element's first unit stored through
  `@A`, A by then the value (assembler error E4535A at -O 0, wrong code
  above); the address now kept in a register (NOBFSTATA). -O 0 `q->f ^=
  k` / `|= k` through a pointer read the field's value into the
  pointer's own register first; that order now only for a unit at a
  symbol (NOBFORKREG). An op= on a unit reached through a word register
  reads the value through that register again instead of evaluating
  the member afresh (NOBFREUSEREG). Runtime tests smg s51, s52.
- Fixed wrong code, large model: a bitfield stored from a value that
  calls a helper (an element's index multiply, MULUL), the unit reached
  through a register (`a[i].f = (a[i].m + k) & 63`, the address in
  RL0): the value went first into RW0, inside RL0, the address lost.
  That order is now kept for units not in a register (NOBFHLPREG). The
  original's form (gold probe gl167: the address in RL0, the other bits
  in RW7, the second address in RL2) is not matched: ours now goes
  through the -O 0 temporaries, which is right (smg s52) but not exact.
- Fixed wrong code (-O 1 and up): a kept scaled index in RW4/RW5 has
  its symbol added in place at its last use, found by the statement's
  line; a bitfield store `a[i].f = (a[i].f + k) & 63` reads the unit
  twice on that line, and the symbol was added twice. Now once, later
  reads through the register as it is (NOCSBLD4TWICE; smg s53). Gold
  probe gl168 keeps the index in RW7 and the row in RW2 instead (not
  matched).
- Fixed wrong code (-O 3 and up): `if (c) A else B; if (c) C else D;`
  merged when A and B write none of c's variables; a store through a
  pointer (`p->f = 2`) was not seen as a write, its base not a variable,
  so `if (p->f) .. else p->f = 2; if (p->f) ..` took the second else.
  With a test reading memory, any store through memory or call in the
  arms now counts (NODUPMEM; smg s54).
- Fixed wrong code (-O 0): `q->f |= 0` / `^= 0` through a pointer in
  RW0 read the field's value into RW0 first, the store then through the
  value (stray writes; smg s55). `|= 0` now keeps the value first in
  RW1, the other bits in RW4, unextended; `^= 0` takes the general
  order (NOBFORKREG; gold probe gl169 matches, gl166 still does).
- Large model: a far bitfield's update with the unit's other bits in RW5
  (R0 needed for the shifts) left RW4 counted as held, so the field's
  own shift `MOV R0, #n` stopped the compile (internal error); RW4 now
  left free there (NOFBFR0FREE; struct batch sg s7209, s7226).
- Large model: `--a[i].m`, m long, reached through a far address
  register: `DECL @RL2+2`, which the assembler refuses (E4535A); now
  loaded, stepped by ADDL/SUBL #n, stored, as a word one is (NORLINCL;
  struct batch sg2 s7347, smg s56).
- Fixed wrong code (all levels): `g[(k * 3) % 3][2]++` and other op= on
  an element member whose index keeps a part in a register (a helper's
  result multiplied): the index was made with RW0, the base, as its
  scratch, the base lost. Now made past RW0, as gold does (NOELEMRT1;
  gold probe gl170 matches; smg s57). Found by the new generator
  mrc-float-kit/arrgen.py (arrays of arrays).
- Fixed wrong code, large model: an element's index made long by its
  cast (`g[2][(k * 2) % 5] ^= 20`, int index) had the row's displacement
  added as a word (`EXTW ; MOVN A, #10 ; ADDW A`), the high word becoming
  the index; now as a long (NOIXLDISPC; smg s58). The original keeps the
  displacement in the instruction instead (gold probe gl171, not
  matched).
- Fixed wrong code, large model at -O 1 and up: a long temporary given a
  pair that holds a value over a loop (`k + 1` kept in RW6) saved it about
  one run but not another, the liveness walk taking the first run's own
  setting of the pair, coming round the loop, for a new setting of the
  word. The pair's other runs now neither read nor set it there
  (NOLSPRUNS; smg s59, arrgen a7511 and four more).
- Fixed wrong code, large model: a word saved about one run, read from
  its slot after it, set again before the next run, was not saved again
  there; the old value came back from the slot (NOLSPSETBETW; smg s60,
  arrgen a7546 -K SIZE).
- Fixed wrong code, large model at -O 1 and up: a word saved about a long
  temporary's run, next mentioned at the next run's start (the
  temporary's own setting), was read back there and saved again at the
  same place, the save first: the slot then held the temporary
  (NOLSPNEXTRUN; smg s61, arrgen a7539).
- Fixed wrong code, large model: a long stored through an address held in
  RL2 (RL1, RL3) whose value's code set that pair or a byte of it (an
  element read through RL2, a shift count in R0) stored to the wrong
  place; the address is now pushed about the value (NORLVALPUSH; smg s62,
  arrgen a7502, a7539). The original makes the index parts first, into
  frame slots, and keeps the address in RL3 (gold probe gl172, not
  matched).
- Fixed wrong code at -O 3 and up (small and medium): a kept scaled index
  read through at two symbols in one statement (`g1[i][j] + g3[i][j]`, or
  two arguments of a call) had the first symbol added in place, the second
  added to that (NOCSBSYMS; smg s62, s63). An assignment's destination is
  not counted (its address is made last, as NOCSBSTLAST).
- Fixed wrong code, large model: a word saved about a long temporary's
  only run in a loop, read from its slot after it, was taken for dead
  there (the run's own setting met coming round the loop) and never read
  back; the next pass saved garbage (NOLSPSELF; smg s64, arrgen a7503).
- Fixed a build failure: `DECL _g` and `INCL _g` (and `@RW0` forms,
  `ADDL A, @RW0`) had no size; taken for two bytes, a short branch over
  them was out of range (E4541A; smg s65, arrgen a7544 medium -O 0).
  Sizes as INCW's and DECW's (the same encoding).
- Fixed wrong code, large model at -O 3: a word saved about a long
  temporary's run and read from its slot after it was left there when the
  next read before the next run lay past a call, jump or label (an
  unrolled loop's second index read RW1 itself, past `CALLP MODW`); now
  read back (NOLSPAGAIN; smg s66, arrgen a7610, a7615).
- Fixed a build failure: `MOV DTB:@RW6, A` (a bank prefix, @RW4 to @RW7
  with no displacement) sized as the plain form plus one, three bytes; the
  assembler encodes @RW6 as @RW6+0, four (NODTBRW47; smg s67, arrgen a7631
  medium -O 1: E4541A).
- Fixed wrong code, large -K SPEED: a long scratch pair's high word read
  alone (the bank, `MOVW A, RW5` after `MOVL RL2, A`) was not tied to the
  pair for RW4 to RW7, and in an unrolled loop's later copies it went to
  RW2 while the pair stayed (NOPAIRHALF47; smg s68, arrgen a7506 and 19
  more).
- NORLVALPUSH revised: the destination's pair, in the address code and the
  store, is renamed to a pair the value's code does not name (RL0, RL3),
  so the allocator keeps the two apart; the push is only the fallback (it
  was wrong where the allocator moved the address pair to RL3 and the
  push still named RW4 and RW5: smg s69, arrgen a7651 -K SPEED)
  (NORLVALREN).
- Fixed wrong code at -O 1 and up (all models): a local aggregate
  initialised from its constant image (`MOVW RW0, #n ; MOVSI`) counted RW0
  down to 0 while a kept copy of a parameter was there (`f(int k) { char
  a[4] = {..}; .. k + k ..}`); RW0 is now saved round the copy for a
  parameter, or a kept value with no lines known, too (NODECLRW0P; smg
  s70; localgen, a new generator of local arrays, switches, shifts and
  division, found it in 15 of 60 programs).
- Fixed a build failure at -O 4/-K SPEED: a switch with no default whose
  case breaks were threaded (a lone break's label dropped, later numbers
  moved down) kept the old name for its label for none, so the jump to
  it went to a label never placed (E4305L); the name is now moved down
  with the others (NOTHRND; localgen l7827).
- Fixed wrong code at -K SPEED: a temporary was given a high local's
  register where that local was set afresh inside the temporary's own
  span (the gap rule took the next setting as "after"), so
  `a[i] / (k % 4 + 1)` lost the element to the inline remainder's local;
  the setting must now come at or after the span's end (NOSEGGAPIN; smg
  s71, localgen l7803, l7812, l7823, l7838, l7856).
- Fixed wrong code at -O 3 and up: a case whose only statement was dead
  (`case 1: t = ..; break;`) had its label threaded to the switch's end,
  and its jump was dropped with it even when the case before fell into it,
  so that case ran on into the next one; the jump is now kept when the
  label is reached by falling in (NOTHRFALL; smg s73, localgen l7865).
- Fixed a build failure at -O 1 and up: `if (!(a && b)) break;` as a
  loop's last test took the then-after-else rule, whose then label is a
  placeholder never placed, but the chain under the `!` jumps to it
  (E4305L L_99999); the rule now also leaves out a chain under `!`
  (NOTANOTCH; smg s75; flowgen, a new control-flow generator, f8134).
- Fixed wrong code at -O 3 and up: a rotated while loop whose test holds
  a ?: took new ?: temporaries for its bottom test, so every later ?: in
  the function used the next planned slot, of the wrong size (a long over
  a saved address, and over the saved frame pointer); the bottom test
  now reuses the entry test's (NOWGTMP; smg s74, flowgen f8137). The
  original keeps that ?: in no frame slot at all here, so this function
  still differs from it.
- Fixed wrong code in the far-data models (COMPACT, LARGE), all levels:
  `a[i].f = a[j].m` (a bit-field of an element set from a member of an
  element of a far array) took the far-element paths, which assume the
  field's unit needs no register; but the destination's address was
  already in RL0, and the source index overwrote it, so the unit was read
  and written at the bare index, without the symbol. Those paths are now
  skipped when the unit is reached through RL0/RW0/RW1 (NOFBFDSTRL0; smg
  s76; miscgen, a new generator of unions, function-pointer tables,
  varargs, static locals, recursion and bit-field arrays).
- Fixed wrong code at -O 1 and up: a comma expression that sets a local
  copied from a parameter (`s = k; acc += (s = f(), t = s + 5, s + t);`)
  had its later reads of s replaced by the parameter's copy (copy
  propagation killed what a statement wrote only after the whole
  statement), and the store was then dropped as dead; the comma's left
  side's writes are now killed before its right side is rewritten
  (NOCOMMAKILL). Then s and t, both set inside the one expression, were
  given one register: the comma interference rule only looked at a comma
  at the top of the statement, now at any comma in it (NOCOMMAIN). smg
  s77; miscgen m8341.
- Fixed wrong code at -O 4/-K SPEED: a frame local loaded into a register
  through A (`MOVW A, @RW3+d / MOVW VWn, A`) was made a direct load when
  the next instruction was a move not naming A, such as `MOV R0, #15`, but
  the one after that (`ASRW A, R0`, the in-line signed remainder) read A,
  never loaded; A must now also be dead past such moves (NOPDMOVR0; smg
  s78, miscgen m8329: a table call through a garbage pointer).
- Fixed wrong code at -O 1 and up: `a <<= n` on a long was made in int
  (the constant just stored to `a` shifted as a word, then widened); the
  word-shift rewrite is now for words only (NOPCOMPL; smg s79, longgen
  g8617).
- Fixed wrong code at -O 1 and up: the code's own long scratch for an add,
  moved off RL0 to RL2 when a variable lives in RW0/RW1, overwrote a
  helper's operand already in RL2 (DIVL's divisor); RL2 or RL3 is now
  taken only when not read after the add before being set again
  (NORL0TMPLV; smg s80, longgen g8608, g8660).
- Fixed wrong code at -O 1 and -K SIZE: with a kept scaled index in RW4/5
  that already had the array's symbol added in place this statement, a
  read of another member of the same element went by `MOVEA RWt, @VWn+sym`
  and added the symbol again; the earlier NOCSBLD4TWICE check now comes
  first (NOCSBADDMV; smg s81, structgen t9037).
- Fixed wrong code at all levels: a ?: whose test is an || or && chain,
  inside another condition (`if (gd == (a > 0 || d > 1 ? 10.0 : -0.75))`):
  the chain took the outer test's pending label (`cond_other`, the if's
  then label) and jumped there; the ?:'s test now starts from a fresh root
  with the outer state set aside (NOCTNEST; smg s82, fltgen f9433). Labels
  and branches now match the original on probes t4, t8-t10. Still open
  there at -O 0: a double ?: value copied again before FCMPL (the
  original compares the ?:'s slot itself), and `gi == (c ? 3 : 4)` loads
  the ?:'s slot first where the original loads gi and compares with it.
- Fixed wrong code in far-data models: `fa[k & 3] = cl(c ? p : q)`, the
  element's index kept in RL0 across the call, which the argument's own
  code also used; as in the original, the index now goes in a frame word
  planned after the ?:'s (NOFIXCOND), the result in RL0 and the address
  in RW4; and the call's registers start from RW4 (NOFIXRT4; gold probes
  g3, g6, g9, g11 match; smg s83, fltgen f9408).
- Fixed wrong code at -O 1 and up: `c = (unsigned char)(int)p;` (p a
  float) into a byte register variable kept FTOI's high byte, the register
  being read whole later; as the original does, it is now extended after
  the conversion (NORVFTOIX) and the "float converted to a byte, stored:
  not extended" rule no longer drops that ZEXT for a register (NOFTOBRV;
  smg s84, fltgen f9402). Still open there: the original folds `d = 1.0;
  d++;` (a double) to a constant and drops the dead double.
- Fixed wrong code in far-data models: a double element at a helper-made
  index (`da[k % 3]`) copied to a frame temporary by MEMCPYFF, inside a
  float operation whose left was already in RL0 (`-fa[i] + (float)da[k %
  3]`, `fa[i] * 2.0f + ...`): the copy's index went to RL0 over the left;
  as in the original it now goes to RL2 then (NOFARIXRT), and an index
  scaled by a power of two is kept unscaled and scaled after the size's
  push (NOFARIXSC; gold probes g5, f5 match). smg s85, fltgen f9457. Still
  open: the original reads a far negated left after such a right (probe
  f3), and loads a constant right first in `fa[i] * 2.0f` (probe f5).
- NOFIXCOND's index words are now given their offsets with the dfront
  doubles, before -O 1's late ?: placement cuts the plan back; they were
  moved with the ?: ones below the locals, onto a double temporary
  (wrong code at -O 1, LARGE/COMPACT; smg s86, fltgen f9416).
- Fixed wrong code at -O 1 in far-data models: NOFARUP (the code's RL0
  moved up to RL2 when variables hold RW0/RW1) moved a negated float left
  onto RL2 where NOFRL2FIX had pinned a helper's right operand (`-p /
  4.0f`, FDIV); it is now skipped when a pinned line uses RL2, RW4 or RW5
  (NOFARUPFIXD; smg s87, fltgen f9427).
- Fixed wrong code at -O 1 and up (seen at -K SIZE, LARGE): a pair (RL0)
  holding a far element's address, its bank and offset read as RW1 and
  @RW0 after a call, moved to RL3, while RW0 was written alone later in
  the function: NOPAIRHALF refused RW0 as a half, so RW1 went with the
  pair (RW7) and RW0's read went with RW0's own later use (RW4). Such a
  word is now a partial half: its reads after a setting of the pair (and
  before a write of its own) move with the pair, the rest are its own
  (NOPAIRHALFP; smg s88, fltgen f9452).
- Fixed wrong code at -O 1 and up: when register allocation fell back
  to the plain locals, the shared float values' temporaries (made early,
  already in the body) got no frame place and were kept at @RW3+0, over
  the saved frame link (NOFCSEFB; smg s89, fltgen f10014, f10010,
  f10084, f10092).
- Fixed wrong code at -K SIZE, LARGE: a pair held in a frame slot across
  calls (NOFTFRAME) when its halves were read in its extent, those reads
  left on the words (the bank from RW1, a local there). Such a pair is
  no longer put in the frame (NOFTFHALF; smg s90, fltgen f10065).
- fltgen.py: seeds from 10000 add op= on float array elements, through
  float and double pointers and on struct members, ++/--, and unsigned
  long, long and unsigned int conversions.
- Fixed wrong code from NOPAIRHALFP (in a7563d4, never merged): a pair
  given a frame slot over a call (NOLSPILLSEG's frame stretch, NOFTFRAME)
  while its partial halves were read there, and the partial halves'
  reads not renamed with the pair on the final map (NOPHALFMAP). Both
  frame paths now refuse such a stretch (NOFTFHALF) (smg s92, miscgen
  m8304 LARGE).
- Fixed wrong code (all builds, far-data models, -O 1 and up): a bit
  field stored through @RL2 (or RW4) shifted into place through `MOV R0,
  #n`, R0 being RW4's low byte, the unit's address broken. Shifted one
  bit at a time there (NOBFINSR0; smg s91, structgen t10407).
- Fixed wrong code (all builds, -O 1 and up): an if test's value kept
  for its arm (cse_iftest try_if), the value `*q` (a struct's first int
  member, folded), replaced the `*q` inside `(*q).m1` in the arm too, so
  q->m1 read q->r0[0]. The value's own type only (NOCSEIFTY; smg s93,
  structgen t10488).
- Fixed (narrowgen seeds 10801-10920):
  - wrong code, -O 0 far data: `x - y`, both holding ?:s, RL0 held (a far
    destination pointer): the right worked out first, the ?: temporaries
    taken out of planned order, a long in a word's slot over the spilled
    compare. Now the left first into RL2, as the commutative case
    (NOLCONDSUB0; smg s95, n10827). The original keeps the pointer in the
    frame instead (not matched).
  - wrong code, far data: a far byte pointer's widened read compared with
    a value using R0 read as a word (NOFARW0B; smg s96).
  - assembly failure, -O 1 and up: `MOVEA RW4, @RW4+191`, a temporary
    with a displacement past a byte's moved from RW0 (no 16-bit form on
    RW4-RW7); made through A as for symbols (NOHIDISP; smg s97, n10880).
  - wrong code, -O 1 and up: `a = (long)s.u`, a a signed char register
    local, kept unextended (NONARCASTSGN; smg s98, n10863).
  - wrong code, -O 1 and up: `f = (--a - d)`, f and a byte register
    locals: f's narrowing taken by a's store (NORVNREG; smg s99, n10813).
  - n10850: host artefact, `(int)d` of a long differs on a 32-bit int host.
- Fixed wrong code (far data, -O 1 and up): a struct argument copied
  from a far element by MOVSI, its count in RW0, a register local in RW0
  counted down. RW0 now kept in RW5 over the copy, the address in RW4,
  as the near copy keeps RW0 in RW4 (NOFARSARG0; smg s100, miscgen
  m11006, m11015, m11040).
- Fixed wrong code from narrowgen batch ng7 (seeds 10921-11040):
  - -O 1 and up: `d = gu = (f ? 81 << 4 : f)`, the ?: folded to the
    constant 1296; the assignment's value kept as 1296, not the byte
    stored (16). A constant past a byte destination now loaded as its
    byte (NOBYTEKNAR; smg s101, n10971).
  - -O 1 and up: `(ts[2] += (v ? b : n)) + k` and `tu[2] -= (g ? x :
    s.c++)`: the compound byte assignment, done as a word operation made
    in codegen, had no spill slot planned; the left spilled into the
    ?:'s own temporary. Now held on the stack over the ?: when no slot
    was planned (NOCSPUNPL; smg s102, s105, n10926, n10928).
  - far data, all levels: `((k | (tu[k] -= g)) & 63) * (d & 15)`: the
    right of the multiply kept in RL2 while the far element's op= put
    its address there. Now kept in RL0 first, as for an operand that
    calls (NOFARRMWRL2; smg s103, n10953).
  - all levels: `s.l = gu = (int)c`: the explicit cast to c's own type
    made the byte narrowing load the whole word, the long given 764
    rather than 252. The cast dropped inside a byte narrowing
    (NONARNOPCAST; smg s104, n11019).
- Open lead: a file with inline assembly anywhere (`#pragma asm` or
  `__asm` in any function) changes the original's line records of an
  empty-bodied while at -O 1: the closing line our NOEMPTYB adds after
  the loop goes before a bit-test branch (BBC/BBS) instead, and for a
  compare loop (`while (v == 0);`) one record before the test and that
  one go, with label numbers shifted by one. The same functions without
  assembly in the file match. Gold probe (scratch) w4.c with w3.c as the
  no-assembly twin; ext bootloader.c _putch_ (MEDIUM, -O 1).
- An empty-bodied while whose test is an && / || chain (under any `!`):
  the closing line that NOEMPTYB adds goes right after the test's first
  branch, doubling the line record there, not at the loop's end
  (NOEMPTYLC; gold probe w6 q1-q7, ext pul.c main
  `while (NOT(IsPulseCaptureFinished()));`, now label-only at -O 1 and
  -K SIZE). Open: `!(!a && ((b && c) || d))` (q1) numbers its inner
  label one higher than the original (a spare taken first).
- Fixed wrong code from narrowgen batch ng9 (seeds 11161-11280):
  - -O 1 and up: `UC f; int n = 256; f = n; return n + f`: a constant
    under a narrowing cast was read through the cast whole (opt
    const_val), f taken as 256. const_val now gives the narrowed value
    (NOCVNARROW; smg s106, n11254).
  - -O 1 and up, memory corrupted: `n = -56; n--; n = x; return n + m`:
    n, read once, was forwarded into its read though stepped; the step
    was left as a decrement through x taken as an address (`DECW @RW0`).
    A stepped variable (or one set by op=) with a constant setting is
    no longer forwarded (NOFWDSTEP; smg s107, n11185).
  - all levels: `s.w = tu[2] = (UC)s.c`: the byte assignment's value,
    used whole, kept as the signed byte read (MOVX). Now read as the
    destination's type, or extended as it (NOBYTERESGN; smg s108,
    n11169).
- Fixed from narrowgen batch ng11 (seeds 11401-11520):
  - assembly failed, far data -O 1 and up: a byte op= 1 through a long
    register made `DEC @RL2`, which has no form; now loaded, operated
    on and stored (NORLINCDEC; smg s109, n11436).
  - wrong code, -O 1 and up: `gi = b = (t ? e : (SC)c--)`, b unsigned
    and dead: cond_temp put the ?: in a temporary and dropped the
    narrowing cast between (as NOCONDIFNAR had fixed for an if's test);
    the casts now kept round the temporary (NOCONDSTNAR; smg s110,
    n11445).
  - wrong code, -O 1 and up: `(m ^ x) ? a : b`, m a long, the xor with
    a constant made word by word (SWAPW between) and the branch read the
    high word's flags only. Tested by ORW A, as for a long & mask
    (NOLXORT; smg s111, n11488).
  - wrong code, -O 1 and up, a pointer parameter's stand-in in RW0/RW1:
    a long local then given RL2 (NOLPSTAND) though a long division or
    product reads it, whose helper takes the right operand in RL2:
    `m % 1000L` gave m % m. Not RL2 then (NOLPSDIV; smg s112, fltgen
    f10394, COMPACT).
- Fixed from flowgen batch fl5 (seeds 11161-11280):
  - assembly failed, -O 1 and up: a loop body's first if decided by a
    constant (`a || !(56 >= 83)`, NOLITIF) left its break to name the
    loop's exit, and the next if, taking the mid-if numbering meant for
    the first, named the exit anew past that jump (an undefined label).
    The constant if now takes it (NOLITBRK; smg s113, f11163).
  - wrong code, -O 3 and up: an unrolled counted loop's one copy left
    over kept its step only when the counter was read after the loop's
    last line; read before it in an enclosing loop it is read again on
    that loop's next round. Gold keeps the step (probe w5). Now kept
    when the loop is nested and the counter is read before it
    (NOREMOUTER; smg s114, f11210).
  - a goto to an undefined label was accepted without an error (found
    while reducing f11163). Now E4016C "undefined label `x' is used as
    destination" at the function's closing brace, as Softune (NOE4016C;
    gold probe w6).
- Fixed from narrowgen batch ng14 (seeds 11761-11880):
  - wrong code, -O 1 and up: `e = gi & (*ps - m); gl = e & 2047;`, e a
    signed char, m a long: e carried in A to its one reader, its value
    the store's implicit narrowing; the reader's promotion, another
    implicit cast, was stripped with it and the long's low word masked.
    The narrowing of a long is now made explicit (NOSUBNAR; smg s115,
    n11873). A word's is left: those paths keep it, and made explicit a
    switch compares the byte by CMP where gold has CMPW (mod
    cd2_key_map).
- Fixed from narrowgen batch ng15 (seeds 11881-12000):
  - wrong code, every level: `(*ps = (SC)(b &= c)) > -1`, b unsigned:
    the value kept for the compare was b's, zero-extended; the cast to
    the destination's signedness was not applied (gold: EXT, probe w7).
    Now extended as the destination on the pointer-store path that
    keeps the value, and in store_value's byte branch (NOPWRESGN; smg
    s116, n11957).
- Fixed from narrowgen batch ng16 (seeds 12001-12120):
  - wrong code, -O 1 and up: `SC e = -43; UC f; f = e; return f + f`
    gave -86: the constant carried through a cast of the same size and
    the other signedness kept its old sign (NOCVRESGN, with NOCVNARROW
    in const_val; smg s117, n12020).
- Fixed from fltgen batch ft8 (seeds 10601-10720):
  - wrong code, far data -O 1: a long temporary nothing could place (a
    float product, the local in RW0/RW1 dead there) was left in RL0 but
    not held, and a far index's RL2 was moved onto RL0 before the
    product was read (`x = cl(fa[k & 3] * 2.0f + (float)da[(k + 1) % 3])`
    after earlier far stores). Such a temporary's pair is now held where
    it lives (NOLKEEPHELD; smg s118, f10662).
- Fixed from narrowgen batch ng18 (seeds 12241-12360):
  - wrong code, -O 1 and up: `SC e; e = gs; ++e; return e + 1000;`:
    the copy's step made by a byte ADD (opt copy_step, codegen
    byte_step), which leaves A zero-extended; a register byte is held
    extended as its type. A signed one is now sign-extended after the
    step (NOBSTEPSGN; smg s119, n12304). Gold forwards it instead (MOVN
    A, #1; ADDW A; EXT, probe w8): a code difference left.
- Fixed from arrgen batch ag7 (seeds 10661-10780):
  - wrong code, far data -O 3 and up: a long temporary deferred to be
    placed after the word ones (NOLDEFER) was not held while a word
    temporary's segment chose its register, then found no other pair
    and stayed: an unrolled copy's read address went to RW5 while RL2
    held the store's address, its bank read from RW5 after. A word
    segment now avoids a deferred long's words where that long has no
    other pair free, if another word will do (NOSEGDEFER; smg s120,
    a10759). Without the "no other pair" condition two mod functions
    (adc_band, adc_debounce) and two corpus -O 4 ones were lost.
- Fixed from narrowgen batch ng22 (seeds 12721-12840):
  - wrong code, all models -O 1 and up (far data shows it): a long left
    side spilled while the ?: on its right was evaluated
    (`((m + s.c) + (g ? e : k)) * ((gs ? gi : b) & *pu)`) took its slot
    offset before cond_to_temp swapped the planned sizes to fit the ?:
    (NOCTSIZE), so the long went into the word slot at @RW3+-2, over the
    saved frame pointer. The swap is now made before the spill's offset
    is taken, when the left side takes no temporaries of its own
    (NOSPLSWAP; smg s121, n12793).
  - NOSEGDEFER's other register can make the code refused (a register
    set over a live local, NOREGCLASH), which sends the function to the
    held-argument and then -O 0 retries; mgb m178 LARGE -O 3 went so and
    ran wrong. A function whose code is refused after NOSEGDEFER fired is
    now made again with it off first (codegen func_m, SEGDEF_OFF).
- Fixed from narrowgen batch ng23 (seeds 12841-12960; n12863 a host
  artefact, `(int)d` of a long past 16 bits):
  - wrong code, far data -O 1 and up: `s.c = *pu = v`, pu loaded into
    RL2 and the chain's value kept in RW4 over it, then stored through
    the clobbered RL2. Optimized, a store through RL2 whose value's
    code sets RW4, RW5 or RL2 first is now refused, so the function is
    made again by the retries (NORLCHAIN; smg s122, n12943). First tried
    as the kept value moved past the pair: that broke far data (a RegL
    marker of 128 gave RW258), sent calls' chains to the retries, and at
    -O 1 put the value in RW6 over register locals (mix6, 17 wrong).
    Gold keeps it in RW7 (probe w9; the function differs from gold).
    it in RW7 (probe w9; the function differs from gold anyway).
- Fixed from flowgen batch fl10 (seeds 11761-11880; ng27 n13439 a host
  artefact):
  - undefined label, -O 3 and up: an if whose test folds to true
    (NOIFKLIT; `gsc > -2 || (u == 1039u || gsc != 12)`, gsc a constant
    static) right after a while loop's top label renamed that label as
    its own (NOKTLAB), and the loop's branch back, made after, named the
    old one. The label is now renamed only if something branches to it
    already (NOKTLOOP; smg s123, f11766).
- Fixed from narrowgen batch ng29 (seeds 13561-13680):
  - wrong code, all models -O 1 and up: a ?: put through a register
    temporary as a call's one argument (NOCONDARG) or as the return
    value (NOCONDRET) lost a narrowing cast between them, found by
    strip_casts: `sink((SC)(c ? gi : n))` and `return (SC)(c ? g : h)`
    passed and returned the word whole. A cast narrower than the ?: is
    now kept about the temporary (NOCARGNAR; smg s124, s125, n13569).
    The same was found by probe for a long `op=` and a long set from a
    long `op` such a ?: (NOCONDOPL, NOCONDOPX: `x |= (SC)(c ? g : h)`,
    `x = gl | (SC)(c ? g : h)`): kept there too (opt recast_narrow; smg
    s126).
- Fixed from narrowgen batch ng30 (seeds 13681-13800):
  - wrong code, all levels and models: a byte set from a word cast of a
    long, its value used, `(s[k].c = (int)d) > 28` and `gi = (g = (short)
    d)`: the word kept, not the byte. Gold treats `(byte)(word)long` as
    `(byte)long`, extending the byte (probes w10, w11 at -O 0 and -O 1,
    a3, a5; a1, a2, a6-a8 already alike). Now so in assign_in,
    store_value and ev_narrow (NOLWNAR; smg s127, s128, n13689). An int
    source needs none: its byte is read with MOVX (a4).
- Fixed from narrowgen batch ng31 (seeds 13801-13920):
  - wrong code, far data at -O 1 and up: `n = x & 2047; tu[k & 7] = n`
    with k a constant local: n left in A for the store, but the index,
    carried in as `(long)4`, was not taken as a constant, so the address
    was made in A over n. Gold folds it to `ADB:_tu+4`; mem_operand now
    takes `&x + (long)k` as a fixed address (NOFARKIX; smg s129, n13861).
    First done in split_disp, which reached far more forms (a function
    leaving its `???` retry for a wrong optimized form, n14162); narrowed
    to mem_operand after batch ng34.
- Fixed from narrowgen batch ng33 (seeds 14041-14160):
  - wrong code, far data at -O 1 and up: `tu[k & 7] |= (k ? n : (b ^
    (gl & 255)))`, a byte or word op= a long ?:, made as the long
    operation with the left spilled, but no slot planned for the spill
    (narrow_long_in is off in far data): the long spilled at @RW3+-2, over
    the saved frame pointer. The planner now plans it as near (NOFARLWSP;
    smg s130, s131, n14154; gold LINK #8 for the same forms, probe y
    g2-g4).
- Fixed from callgen batch cg15 (seeds 11881-12000):
  - wrong code at -O 1 and up, near data: `p->w = s[j].a = tb[i]` with
    p moved to RW4 by the register renaming: high_index made the element
    store through RW4 (index in RW6) without asking whether RW4 was free,
    so p->w went to s[j].w. It now takes RW4 only when RW4 is set before
    it is read after the store, else falls back to its other forms
    (NOHI4LIVE; smg s132, c12000).
- Fixed from narrowgen batch ng34 (seeds 14161-14280):
  - wrong code, far data at -O 1 and up: `s[k & 3].u |= (UC)(m ^ c)`
    with k a constant local: the index `(long)0` not taken as a constant
    by elem_shared_rmw, so the shared base-in-RW0 form was used and its
    base overwritten by the long operand made in RL0. A cast constant
    index is now a constant there too (NOELEMKC; smg s133, n14162).
- Fixed from narrowgen batch ng36 (seeds 14401-14520) and callgen batch
  cg16 (seeds 12001-12120):
  - wrong code, far data at -O 1 and up: `ti[c & 7] = b = (c ? m + gu :
    gi)`, b a dead byte, the ?: long: the index spilled, the ?: in its
    temporary, reloaded and stored without the byte's narrowing (cond_in
    looks through the cast). Now narrowed after the reload (NOCSPIXBYTE;
    smg s134, s135, n14496). Not in cond_in itself: the frame plan keys
    on it (lib _doprnt, _doscan -O 0 moved).
  - wrong code, far data at -O 1 and up: `tb[1] = x = r * 2`, x kept in
    RW0: `MOVW A, RW1; MOVW RW0, A` made `MOVW RW0, RW1` though the far
    store after it (`MOV A, #bnksym _tb; MOV ADB, A; SWAPW`) reads the old
    A back from AH. param_direct now sees that bank sequence as reading A
    (NOPDBANK; c12103, shown once NOFARKIX folded the address).
- Fixed from arrgen batch ag15 (seeds 11621-11740):
  - wrong code at -O 3 and up, far data: `MOVW A, RW1; MOVW RW2, A; MOVN
    A, #3; CALLP MODW` made `MOVW RW2, RW1` by param_direct, MODW then
    dividing the old A (acc's value) for `i * 3 % 3`. A load into A then
    a helper call now counts as reading the old A (NOPDHELP; smg s136,
    a11702).
- Fixed from callgen batch cg17 (seeds 12121-12240):
  - wrong code at -O 1 and up, all models: `x = y = tb[i]; return (x +
    y + k) & 1023;`, x kept in A so the chain folded into the return,
    y's set and k's last read then in one node: y given k's register.
    A named local set inside an expression now interferes with every
    local read after it there (NOINNERNAMED; smg s137, c12214).
- Fixed from narrowgen batch ng39 (seeds 14761-14880):
  - wrong code at -O 1 and up, all models: `UC f; f = a; ... (*pu - f)
    >= a`, a a signed byte parameter: f's reads given a's, read signed.
    NOSGNCOPY (no copy across byte signedness) exempted parameters,
    which NOPARAMCP has since made copy candidates; now it covers them
    (NOSGNCPP; smg s138, n14844).
- Fixed from fltgen batch ft17 (seeds 11681-11800):
  - wrong code at -O 1 and up: `fa[k & 3] -= (c ? x : gf); x -= (!q ? p
    : gf);`, float compound assignments: each made as `l = l op r`
    through assign(), which synced the temporaries to that form's count
    (its left spilled about the ?:, 2 slots), not the compound's plan
    (1): a slot passed over, the next ?: then given x's own frame slot.
    The made form now goes straight to assign_top (NOFOPSYNC; smg s139,
    t11686).
- Fixed from fltgen batch ft17:
  - wrong code at LARGE -O 1 and up: `x = cl(((fa[k & 3] >= 0.0f) ||
    (gd >= 1.0)) ? (fa[k & 3] / 2.0f) : (gf / 2.0f));`, the ?:'s arms
    each setting FDIV's divisor in RL2 and branching to a join that
    calls it: RL2 was held only up to a call in the same straight run,
    so the far element's RL0 was moved to RL2 over it and the divisor
    to RL3. RL2 is now held to the BRA or the label of a join whose
    first line is a helper call (NORL2JOIN; smg s140, t11743).
- Fixed from narrowgen batch ng40 (seeds 14881-15000):
  - wrong code at every level, small data: `s[k & 3].w = *ps = ((int)c);`
    with *ps a signed char: the explicit cast to c's own type under the
    byte's narrowing sent the value through ev_narrow, which reads only
    the byte for the store, and s.w got c whole (-196, not 60). Without
    the cast the byte cast is explicit (MOVX, the value extended); with
    it the same now (NOPWNOPCAST; smg s141, n14918; gold MOVX, as
    without the cast).
  - wrong code at -O 3 and up, small data (the program restarted, its
    frame pointer lost): `((m + *pu) ? m : (UC)k) & 63) * (((gs & 63) *
    9 | (k ? a : b)) & 15)`: the plan held the word ?:, the long ?:, then
    the Or's left spill; made, the spill came second and took the long
    slot, the long ?: left the word slot at @RW3+-2, over the saved RW3.
    The spill's slot is now swapped for a later planned one of its size,
    as cond_to_temp does for a ?: (NOSPLFIT; smg s142, n14913).
- Fixed from fltgen batch ft18 (seeds 11801-11920):
  - wrong code, small data: `if (gs.f <= ((c && e == 1.0) ? y : x))`,
    the float compare's left copied to a frame slot before the ?:
    (fq_left_copy) with no slot planned for it (only + - * / had one):
    optimized, the copy and the ?: in one slot, the ?: compared with
    itself; unoptimized, the copy at @RW3+-2 over the saved frame
    pointer, the program restarting. Planned now as for arithmetic
    (NOFQCMPPLAN; smg s143, s144, t11917; gold frame the same).
- Exactness: `x &= 0xFF` on a word variable made as `x = (unsigned
  char)x`, the byte read zero-extended and stored whole, as the original
  does (`MOV A, x` / `MOVW x, A` at -O 0, ZEXT optimized; was `MOVW A,
  #255` / `ANDW x, A`) (NOAND255; found beside t11917; the -O 1 form
  of `int j = k; j &= 0xFF;` still differs by one line, as it does
  for the cast written out).
- Fixed from narrowgen batch ng41 (seeds 15001-15120):
  - wrong code at -O 1 and up: `e = gu; *pu = (((e + s[k & 3].c) + k) >
    *pu)`, e a signed char, gu unsigned: e's value put in its place as
    `(SC)gu`, and the byte operation's path through strip_casts read gu
    zero-extended (MOV, 250 not -6). Each byte is now read as the
    outermost byte type over it (NOXBSGN; smg s145, n15052; gold MOVX).
  - (NOSPLFIT first checked the spill's slot before the left side was
    made; a left side with ?: temporaries of its own then had the
    wrong slot swapped, the next ?: overlapping the spill: wrong code
    at every level in mix6 n9329, caught by the gate. The check is now
    made after the left side, where the slot is taken; smg s146.)
- Fixed from narrowgen batch ng42 (seeds 15121-15240):
  - did not assemble (E4329L), -O 1 and up, small data: a leaf's
    `(ts[k & 7]-- ^ (b >> 3)) & gs`, the left kept in RW4 (NOLEAFOP4)
    and its element's pointer in RW0 before the span moved to RW4 too
    (NOT4PRE): `@RW0+_ts` became `@RW4+_ts`, a 16-bit displacement RW4
    cannot take. A line with a displacement past a byte's now keeps
    NOT4PRE off (NOT4PREDISP; n15169).
- Fixed from miscgen batch mc20 (seeds 13201-13320):
  - wrong code at -O 1 and up, far data: `take(tab[(t + 1) & 3])` with t
    known, the far struct argument named (`#LI_2+20`), copied by MOVSI
    with its count in RW0 while k lived there: k read as 10 after.
    RW0 is now kept in RW4 over the copy, as NOFARSARG0 does for a
    computed address (NOFARSARGN; smg s148, m13314; gold `MOVW RW4,
    RW0` / `MOVW RW0, RW4` the same).
- Fixed from callgen batch cg21 (seeds 12601-12720):
  - wrong code at -O 1 and up, small data: `tb[i] = p->l = r * 2`, the
    chain's long kept in RL0 and tb[i]'s address then made in RW0, over
    its low word (chain_keep's late byte address). Past RL0 the address
    is in RW4 and the low word read alone (NOCHAINRL0; smg s149,
    c12668; gold the same, byte for byte).
- Fixed from flowgen batch fl18 (seeds 12721-12840):
  - wrong code at -O 1 and up, small data (memory written through a
    garbage pointer): `acc += (c ? x : y)` with acc a long reached
    through the global-address register `.g`, put in after the ?: plan
    saw acc itself: the compound's spills (old value, address) were
    unplanned, the long over the address's slot. A `*.g` is now taken
    as the global it stands for: no compound spill, no left spill
    (NOCSPGADDR; smg s150, f12801; gold reads acc directly).
- Fixed from narrowgen batch ng44 (seeds 15361-15480):
  - wrong code at -O 1 and up: `if ((f = *ps) > 47)`, f unsigned, *ps
    signed, f's store dropped (dead) and *ps kept from the test for the
    arm (cse_iftest): the temporary wrapped the cast to unsigned with
    *ps's own (signed) type, so the test compared signed. The cast is
    now left outside (NOCSEIFSGN; smg s151, n15447).
- Fixed from narrowgen batch ng45 (seeds 15481-15600):
  - wrong code at -O 0, far data: `tu[k & 7] ^= (long)d` (byte element,
    long operand), indexed_rmw's simple-operand path loaded d with MOVL,
    which overwrites A (the element) instead of pushing it, so XORW A
    xored d's two halves. A long operand now takes the general path
    (NOIXRMWL; smg s152, n15590). Gold does the op as a long
    (MOV A,@RL2; EXTW; XORL A,@RW3+12): an exactness difference left.
- Fixed from narrowgen batch ng48 (seeds 15841-15960):
  - wrong code at -O 1 and up: `b = (int)(f + 200)`, b an unsigned char
    parameter in a register, f a local constant: lc_fold_word folded
    f + 200 to 346 but left the casts over it, and the store into the
    register kept 346. A narrowing cast over a folded constant is now
    folded too, the value wrapped (NOLCWCAST; smg s153, n15860).
  - wrong code at -O 1 and up, near data: `b = (int)d`, b an unsigned
    char parameter in a register, d a long: MOVL left the low word whole
    in b's register. Extended now, as `b = d` already was (NORVLWX;
    smg s154, n15855; gold the same, byte for byte).
- Fixed from fltgen batch ft27 (seeds 12881-13000):
  - wrong code at -O 1 and -O 3, far data: `gs.f -= 2.0f` (a far
    struct's float) added: the constant negated in RL2 with the bank
    register set between the XORW and its read-back, so NOFNEGFIX did not
    pin it; RL2 renamed RL3 and the XORW left on RW5. The bank lines are
    now passed over (NOFNEGBNK; smg s155, t12958).
- Fixed from arrgen batch ag27 (seeds 12941-13060):
  - wrong code at -K SIZE, near data: `g2[2][(k * 3) % 5]--` in a loop,
    the product kept in a frame slot: param_direct made `MOVW A, @RW3+-2;
    MOVW RW7, A` one load into RW7, A taken as dead before `MOVN A, #5`,
    but MODW then divided AH, the A from before. A helper call after
    the load now counts as reading both (NOPDHLPAH; smg s156, a13123).
- Fixed from narrowgen batch ng54 (seeds 16561-16680):
  - wrong code at -O 1 and up, near data: `e = (long)d`, e a signed
    char in a register, d a long: as NORVLWX, through a long cast (a
    no-op) the MOVL's low word kept whole. Extended now (NORVLLX; smg
    s157, n16597; gold EXT the same; gold also drops the dead MOVW RW4,
    the known allocation difference).
- Fixed from callgen batch cg32 (seeds 13921-14040):
  - wrong code at -O 3 and up, far data: `s[j].t[i & 3] = (ti[j] +=
    nx(r) + nx(i))`, the element address (j * 12 by MULL) renamed from
    RL2 to RL3 by NORLVALREN, MULL's operand with it: MULL reads RL2
    unnamed. No rename now when the address code calls such a helper
    (NORLVALHLP; smg s158, c13956). The function now goes to the retry
    form (right, not gold's form): open exactness item.
- Fixed from callgen batch cg33 (seeds 14041-14160):
  - wrong code at -O 1 and up, far data: `g = ti[i] = (r ? nx(i) : i)`,
    the long row i * 2 (.lc) set inside the expression, before the ?:
    read i (.cse in RW0), given RL0: the flow saw .cse's last read and
    .lc's set in one node, no overlap. A long set inside an expression
    now clashes with a word read in the same statement (NOLINTRA; smg
    s159, c14147).
- Fixed from flowgen batch fl31 (seeds 14281-14400):
  - wrong code at -O 3 and up: `s = <pure value of x>; x = ..; x = ..;
    if (u & 1) s = ..;` sink_to_else moved the first store into the
    else past the two stores to x, which it read. Statements between
    that write what a moved pure value reads (or memory, or call, when
    it reads memory) now stop the move (NOSINKRD; smg s160, f14337).
- Fixed from narrowgen batch ng58 (seeds 17041-17160):
  - wrong code at -O 1 and up, near data: `m = b = s[k & 3].u; return
    m + b + e;` m's value carried in A into the return, where b was
    read first, before its store. A value that itself stores to a
    variable the next statement reads is no longer carried (NOFWDNEST;
    smg s161, n17088).
- Fixed from fltgen batch ft37 (seeds 14081-14200):
  - wrong code at -O 4 and -K SIZE, far data: `fa[i & 3] = cl(y)`,
    the element's address kept in RL0 over the call, moved to RL3; RW0
    read as its offset there, but also a word of its own elsewhere, and
    the word's own split rename (RW4) took that line too, so the store
    went through the call's result. The word's lines no longer include
    those owned by the pair (NOPHSEGW; smg s162, t14135).
- Fixed from arrgen batch ag39 (seeds 14501-14620):
  - wrong code at -O 1, far data: a long spill around RL3 left the
    loop's `i * 3` (RW7) in its frame slot after one read, counting on
    the next run to read it back; that run was in an if's arm, so on
    the else path RW7 kept the address. The value is left in the slot
    only when the next run is reached with no label or jump between
    (NOLSPMEMBR; smg s163, a14592).
- Fixed from callgen batch cg42 (seeds 15121-15240):
  - wrong code at -K SIZE, near data: `*q = p->l = h = (int)(nl(r) &
    511)`, the pointer's load moved down to the store (NOKSPTR) and
    swapped with the value's register, landing in RW4 while the long
    was kept in RL2: *q got q. The move is skipped when the pointer's
    final register is a word of a long pair the statement uses
    (NOKSPTRL; smg s164, c15212).
- Fixed from narrowgen batch ng66 (seeds 18001-18120):
  - wrong code at -O 1 and up, near data: `*ps = (tu[k & 7] ^= (c ? a
    : f + a))` with k known (4): planned with one ?: slot, but made as
    `tu[4] ^= ..`, whose plan made again has two; the statement's
    sync passed over the return's long ?: slot, the return's longs
    then at @RW3+-2, over the saved frame pointer. The sync is skipped
    when the plan made again disagrees in size with the function's
    there (NOTSYNCSZ), and the left of such an unplanned spill is held
    on the stack, not put in another expression's slot (NOCSPMISS;
    smg s165, n18074).
- Fixed from narrowgen batch ng69 (seeds 18361-18480):
  - wrong code at -O 1 and up, every model: `UC f; f = vs; gi = (int)f
    & 2047;` with vs a volatile signed char: the value carried in A
    (NOFWDVOLB) was vs's, sign-extended, read as f's. A byte set from
    a byte of the other signedness is no longer carried (NOFWDSGNB;
    smg s166, n18425).
- Fixed from localgen batch lc46 (seeds 15721-15840):
  - wrong code at -K SPEED, far data: `a0[r][c]` in a frame array, the
    column's offset, spilled to RL3 over the row's MULL; the product,
    no pair free either, then spilled to RL3 too, inside it: the spill
    made the two runs one and saved nothing between. A pair another
    spill already takes over in that stretch is no longer chosen
    (NOLSPHELD; smg s167, c15740). (A first version, refusing any pair
    a temporary placed there held, broke gate set mgd m378 and m386.)
- Fixed from narrowgen batch ng71 (seeds 18601-18720):
  - assembly error at -O 1 and up, every model: a long kept in A from
    the statement before (a call's value, a volatile read) added to a
    constant: the constant loaded over it and `ADDL A, A` emitted. A
    long's operand kept in A is no longer taken as a memory operand
    there (NOLINAOP; smg s168, n18680).
- Fixed from narrowgen batch ng73 (seeds 18841-18960):
  - wrong code at -O 1 and up, every model: `n = (... ^ (tu[k & 7] -=
    (n ? n : n))) & 2047;` then a statement with two ?:s: the
    assignment planned one slot, the subtraction's left side spilled
    into the next statement's first, which then had its two values in
    one slot at @RW3+-2. A spill past the assignment's planned
    temporaries is held on the stack, and the subtraction's end kept
    within the assignment's (NOCSPSETEND; smg s169, n18939).

## Merge of wt-ctl (-O 1 ext round, 27 commits from 7a87acd)

Both branches had worked on the same ext functions; where the two made
the same rule (NOVOIDKLN, NORL3RD, NOPRMWD, NOCMPAVB, NOCALLRVL/NOFPREG,
NOFWDDW/NODWFWDA, NOPDSHA/NOPDUNARY, NOCSBELSM2/NOCSBIXMV, NOW1LN/
NOW1NOLN) master's form is kept, wt-ctl's where it was the stricter one
(NORL3RD with NOR3KEEPA). Losses against master after the merge, fixed:
- ext bootloader.c get_ch_, every level: wt-ctl's NOIOADDR1O put the
  value first at -O 1 for any io read; a plain io byte stored as it is
  keeps the address first (NOIOADDR1OB; gold probe io1 s1-s8).
- ext tcp.c tcp_close, udp.c udp_getsocket at -K SIZE: wt-ctl's
  pointer copy for an operation in place (NORMWPCP) now off at -K SIZE,
  as master's NORMWCOPY (NORMWPCPK).
- corpus ser9 i2c_read at -O 1 and -K SIZE: a loop's first test known
  when the locals set before it are word values worked out; a byte or a
  long one set to anything keeps it unknown (NOOLKEEPSZ; gold probe
  ol10 r1-r7).
After the merge: ext O1 576, O3 491, O4/KSPEED 471, KSIZE 556 (master
573/489/469/554); corpus 1659, mod 1626; smg 4056/4056.
wt-ctl's uncommitted NOBYTESGN fix is not needed: master's byte-sign
fixes already give the right values (probe bz1, wrong on wt-ctl).

## -O 1 after the wt-ctl merge (2026-12-22)

- A long member of a global structure worked by a run of op=s,
  `s.t *= 10; s.t += ch;` (ext pop3_client.c pop3c_parselist): the run is
  one expression, the member stored once, every statement's line before
  it; a first multiplication (a helper call) has its value kept in a
  register, the other lines after it, and unrelated statements may come
  between; `s.t = s.t op x` counts as an op=; only read after, the value
  is stored at once and read from the register (NOCSGMLOP; gold probes
  m1, m2 l1-l8, m4 a1-a4).
- A long `(x | k) op y`, `(x ^ k) op y`: the left first, kept in RL0, as
  for a shift or an and (NOLOPFIRSTOX; gold probe m5 b1-b5).
- `x op= k` or `x + k` on a long A holds just after it was stored there:
  `ADDL A, #k` (NOLADDKA; gold probe m6 n1, n2, n6).
- A long multiplication of a computed left by a plain right: the left
  first into RL2 (NOLMULCF; gold probe m8 p1-p8).
- A word parameter's element index in a loop, `g[a]`, its `a * 2`
  hoisted before the loop like a product by a larger constant (NOLHW2;
  gold probe r2 h1-h7, h9); such an element a direct operand,
  `ADDW A, @RW1+_g` (NOLHIXOP; r2 h9).
- A loop entered at its test, the test a plain word global's read
  (`while (x)`): the body's first reload of it dropped when it is
  stored straight away, as for a register (NOLOOPAM; gold probe r8 u2,
  u5, r7 t6); a byte's is read again (u3).
- A named pointer never read through (`pSize = &size`, only passed):
  not weighted up as pointers are (NOPMULNDR; gold probe r9 v1).
- A named long never shifted and set only from calls' values: RL0 as
  usual, not sent to the frame by NOLONGRANK (NOLRANKNS; r9 v1; one set
  from a product stays in the frame, system.c ltoa `comp`).
- A stepped loop's body led by an if without an else, another if or
  switch later, its last a plain statement (`if (h > 8) h = 0; ...
  switch ...; h++;`): the step's label numbered after the body, not
  before the second if (NOPRELASTP; gold probes s2 a1-a7, s4 b1-b6; ext
  tcp.c tcp_poll, the label drift of the functions after it).
- A chain's extra label for a byte or memory lead (`a && (*p ...)`):
  when the lead is two chains down, `!a && ((*p && c) || d)`, numbered
  only after the whole test (NOLEADDEEP; gold probes s8 k3, s11 m4, m5,
  m7, m8, s5 c2; ext PUL pul.c main; -O 1 only, corpus clk).
- A long member stored, then op=s straight after whose values call
  something (`p.seqno = in() << 24; p.seqno |= in() << 16; ...`): each
  still stored, the running value kept in RL3 over the calls and read
  from there (NOCSGMSTF, NOCSGMSTF3; gold probe s15 q1, ext tcp.c
  process_tcp_in); a word member is read again before each call (s13
  o7).
- An if whose end label is placed just before an empty if with a pure
  test (`if (a) { ...; return; } if (b == K) {}`): the label renamed to
  the empty if's end, the later number, and the empty if's line not
  given; not when the empty test reads through a pointer (`m->rtr == 0`)
  (NOEMPTYIFLAB; gold probes p7 s16 r1-r4, p8 q12; ext tcp.c
  process_tcp_in, lifegrd.c proceedNMTerror). -O 1 only.
- Softune's basic block holds at most 255 tree nodes: a longer straight
  run takes a label number at the statement that passes 255, and the
  count starts again (NOBLKSPLIT). Counted on the source as written
  (before our passes; a dead `p++` still counts), reset by every jump,
  label and test (calls do not reset). Costs: a constant 0, named memory
  at a fixed place 1, a read through a pointer 2, a widening cast 1 (a
  narrowing one only over a pointer read), an operator 1, a call 1 and
  each argument 1 more (its own conversion free), `p++` for its value 2,
  3 for a pointer, `x++` alone 4, `x op= y` 2 + 2x + y. -O 1 and -O 3
  only: -K SIZE and -O 4 split later, -O 0 never (gold probes p8
  n10-n130, cal c0-c5, d1-d10, r1-r4, a30-a40; ext tcp.c
  process_tcp_out). At -O 3 the late pass numbers as if no block had
  filled in the first (NOBLKLATE; ext tcp.c tcp_getsocket, tcp_poll).
- `s.u.m[x]`, m at offset 0 inside a member at a further offset: the
  chain's whole offset from s, as for `s.m[x]` (NOMEMB0U; gold probes p8
  q2, q1 a5); `s.m[x + k]` with s static: the constant joins the symbol,
  `x + (&s + (d + k))`, as for a plain array; not `x - k` (NOMEMKFOLD;
  gold probes p8 q6, q2; rx8 9.55 tuner.c tuner_am_show for `- 1`).
- A multi-bit field's zero test: the word mask printed unsigned,
  `ANDW A, #65520` (NOBFTESTU; gold probe p8 q11, rx8 9.55 xcd.c
  xcd_confirm).
- -O 0 (the default level, as the rx8 9.55 build): `s.m[x + k]` keeps
  the member's offset a displacement and adds only k to the symbol,
  `(x + (&s + k)) + d`, `ADDW A, #_s+1` then `@RW0+2` (NOMEMKFOLD0;
  gold probes p8 q6, q2, q9 at -O 0; rx8 9.55 af.c rds_group_0,
  rds_group_14_ps); `s.u.m[x]` there too as `s.m[x]` (NOMEMB0U).
- Far data, a chain of long stores of a constant, `s[n].l4 = s[n].l8 = 0`,
  its value not wanted: the outer address's offset first as before, not
  the value first (NOLVALFK; gold probe p8 q14 h1, h2, h8; corpus
  -model LARGE af.c rds_station_clear, lost since NOLVALFIRST on 17
  December). The other chains there (h3-h7, a variable's or a call's
  value) still differ either way: open.
- -O 1 and up, an if in an inlined copy: its else and end labels are
  numbered where they are placed, not when the if starts; the if itself
  still takes one number at its start (NOINLLAZY; gold probes p8 i1-i6,
  j2, j3, j7, j8, q15-q19; ext MXenZen DIOv1 main).
- Open, an inlined copy with a loop in it, inside `for(;;)`: gold's
  labels before the copy are one lower (probes p8 k1-k8; ext MXenZen
  SERv2 main); in a `while` the jump to the copy loop's test is kept as
  a jump of its own, where we thread it (k9). Not wrong code. Also open:
  an empty loop in a copy whose test is an || (`while (!(a || b));`):
  gold's exit is the chain's own label, numbered after the loop's four,
  ours the loop's (p8 r1, r3; outside a copy both agree, r4; ext MXenZen
  PUL main). And a copy (with an argument) ending in an if: gold's end
  is the copy's exit, in a for the step's label, outside numbered after
  the next copy (p8 s1); ours the if's own end.
- -O 1, a register local set from a volatile word member of a static
  (an __io struct's): straight into the register, `MOVW RW0, _cl`
  (NOVOLRVM, NOVOLRV widened; gold probes p8 t3 b3, t2).
- Open, ext CAN.c onCANTransmit_0/1: `tcr = cl.tcr; cl.tcr &= ~tcr;`
  gold keeps tcr in A and reads the compound's volatile left side first
  into a register of its own, as a local (`MOVW RW0, _cl+6; NOTW A;
  ANDW A, RW0`); with a later `~tcr` the CSE takes the next register
  (p8 t2, t3 b1, b2, b5). We give tcr a register.
- -O 1 and up, a hoisted row read only as `&g + row + i + d`, d a
  member's offset, the row's product made nowhere else: d added where
  the row is made (`LSLW A; ... ADDW A, #25`), the addresses without it
  (NOLHDISP; gold probes p8 u1, u2 h1-h6). Not when the product is also
  made in an if's test above (NOLHIDX's case; corpus misc.c name_find,
  af.c). Open: ext D1Ware.c GetDataWare's and p8 u2 h1, h2, h6's
  register order of the row and the index (byte against word index).
- -O 1 and up, an if's test made two constants compared by a local's
  known value (local_const, carried past an if or a switch): folded as a
  literal test is, its labels still taken, the label just before named
  as its own (NOIFKLOC; gold probes p8 v1-v4). That rename looks past a
  switch's closing line (NOKTLABLN) and at all the labels at the spot
  (NOKTLABSET), but not for an else's if (corpus tuner.c
  tuner_band_next). Open: a known false test after an if testing the
  same thing, gold's first if jumping past both (p8 v3d); ext
  nsc_api.c NSCDataTransfer's RW0 kept across MOVSI.
- Open, a long set only from a shift in a loop, a word local live
  across it (ext util.c putBIN_lword, p8 w1 pb, w2 q2-q4): gold keeps
  it in RL2, the word local in RW0; we give the frame (NOLONGRANK). An
  exemption alone gives RL0 and moves the word; and gold's ._SYMBOL for
  it says RW0 (q4) or RW4 (pb), not its register: open.
- NOIORMW5: a word read only as the value of an io or volatile word's
  `op=` (`~bitmask`'s copy) goes in RW5, RW4 left for the word's read;
  set inside the op=, A is loaded back from RW4 and the register is the
  operand (ext CAN.c configure_msgbox_0/1, p8 y1 c2). Open: y1 c1.
- NOCVTOSH: `x op= (c ? a : b) << k` (k computed), x a register local:
  `.ct = x, .ct2 = c ? a : b, x = .ct op (.ct2 << k)`; NOCTDEADO: a .ct
  set in a node not live with a local whose next event there is its
  own setting, the .ct not read after (ext NDD21.c Convert_n, p8 z3).
- Open, ?: values inside expressions (p8 z1, z2 h1-h7; ext NDD22.c
  DriverNDD): gold -O 1 keeps every one in a register (RW5, RW4 in a
  leaf; reused once dead; RW6/RW2 with calls), its arms storing it
  straight when not constants; we use frame slots (cond_to_temp). Gold
  never has such a frame slot at -O 1 in ext or the corpus.
- NOINNERPRIOR: a known-true loop first in a while's or for(;;)'s body
  is entered at its test (NOINNERFIRST) only when another loop came
  before in the function (p8 z5 k1, z6 m2-m7, zc v1-v3; ext D1Ware.c
  GetDataWare; kept: corpus ser9 i2c_read). Left in those probes:
  register order of the index and the row (u1, v1, v3, s1).
- NOSJRET: -O 1, a loop body's last if/else whose then-arm ends in an
  if without an else that leaves (`if (k) return x;`): no step join, its
  end label kept, the step's markers after it (p8 ze x2, zd w4; ext
  sdo.c sendSDO at -K SIZE). Open, ext system.c bufsearch: `position`
  read once into RW4 for `target += position; i = position;`, and the
  jump into the step its own label after the markers.
- NOGOPASS: `g = X; ..; g op= Y`, g a plain global scalar (a byte
  pointer too), X and Y pure, X no memory read: `g = X op Y`, the first
  store gone, its line kept; once only (p8 zj e1-e8, zk f1-f4; kept
  apart: corpus audio.c audio_set_mid, vol.c vol_adjust, a table read).
  No ext gain; miscgen 17521-17640 2880/2880.
- NOLHCSECP: a loop's hoisted `.lh = .cse` copy, the kept value set
  before the loop (not in its init), never set in it, not read past it:
  the kept value read instead (p8 zl; ext nmtMaster.c
  masterReadNodeState left on register order; kept: corpus af.c
  rds_station_add_af, read after the loop).
- Loop copies of kept values (gold probes p8 zl, zm h1-h4; ext
  nmtMaster.c masterReadNodeState both copies gained):
  NOLHCSECP now also needs the value set in an enclosing block, not
  beside the loop (zm keeps its copies); NOLHCPBRA: a loop whose init
  copies a value set beside it entered at its test (corpus af.c
  rds_station_add_af, set further out, not); NOCSELH45: with calls, a
  copied value read in no loop takes RW4/RW5, the code's one temporary
  within its lines moved to the first free of RW5-RW7; NOLHCPFIRST: with
  calls, each loop's last copy (or last value read in place of its copy)
  coloured before the named locals; NOLHSRCADD: an add reads a copied
  value first. Leaf functions (zm h5) not done. arrgen 16301-16420
  2880/2880.
- NOKTPRELN (NOKTPRESYM): -O 1, an if folded true with no else: the
  line and symbol records just before it, no code since, dropped (p8 zp
  s1, s2, s4; not after a label: mod tuner.c tuner_band_next).
- NODECLRW0ALL: above -O 0, RW0 always saved round a local aggregate's
  initializer copy (ext gold 5 of 5 at each level; p8 zq, zr).
  NOKTSWLN: an if folded true after code, dropping a hollow switch's
  break line: the switch's own line and its first arm's set aside for
  the block's end (p8 zs t1-t3). Gained ext nsc_api.c NSCDataTransfer.
  structgen 16661-16780 2880/2880.
- NOVOLRVMN: a register local set from an io word reached through a
  member of a member (`_canl0.bvalr.word`): straight into the register.
  NOCNIO4: -O 1, a kept complement read by an io word's `op=` and later
  too, no call across it: RW4 first, the code's temporary within its
  lines moved to the lowest free register (p8 zt u1, u2; ext CAN.c
  onCANTransmit_0/1 gained). Open: zt u3, a word read once kept in A
  across the direct load.
- Open leads: m7 n7 (`s.t *= ch; s.t += 10`: the product carried in A,
  no RL0), n10 (a parameter read twice in the run loaded once into RL0
  first), m6 n8 (`gl = a; gl += 10` made `gl = a + 10`); an empty
  `while (c);` in a file with inline assembly anywhere (`#pragma asm` or
  `__asm`): a bit test's loop has one of its lines moved before the
  branch, a plain test's two lines fewer and one label number fewer
  (gold probes wa0-wa2; ext bootloader.c putch_).
- Most -O 1 misses now differ only in the next function's parameter
  records (the chunk holds the next function's ._FPARAM block): that
  function's allocation, the real miss.
- gl133 closed (ext ip.c ip_checksum; gold probes p8 zv, zw w1-w3, zx
  x1-x3, zz y1-y3). -O 1 and up:
  - NOBYTEADDT: two unsigned bytes added and made a byte, the right a
    byte in the frame or near memory, the left not a register local:
    `MOV A, x ; ADD A, y`.
  - NOADDZB: no ZEXT straight after such a byte `ADD A, mem` (A is
    already zero-extended, as after a byte load: NOAXZB).
  - NOBYTEADDRV: two unsigned bytes added, the right a register local:
    `ADDW A, RWn` (not pushed and added from the stack).
  - NOCMPRVASG: a compare against a register local whose other side is
    an assignment to a register local, `(l = l + b) < b`: `CMPW A, RWn`.
  - NOASGRMWV: `l = l + b` with both register words and the value
    wanted: added in place (`MOVW A, RWb ; ADDW RWl, A`), then read.
  - NOFWDDEADDEF: `l = x; l = l + b; return l;` the first set, dead,
    not counted as a set of l, so l stays in A (gold: no register).
    Only when the next statement returns l itself (`return l + b`
    keeps l in a register: zx x2, zw w3).
  - NOSHL8RV: `(U16)b << 8` with b a byte register local: ZEXT before
    the SWAP (a register byte is zero-extended all the same, so not
    wrong code).
  - NOROPUB: an unsigned byte that is an integer operation's right
    operand is not put in RW1 first by NOOPRW1 (gold RW2), unless it is
    read within an address's arithmetic (an index: ext nmtMaster.c
    initCANopenMaster keeps its j in RW1). Signed bytes stay in (corpus
    md_scroll).
  - Left open: ip_checksum still misses in the ext set only because its
    chunk holds ip_checksum_buf's parameter records. ip_checksum_buf
    itself: gold keeps the long temp in RL0, dat in the frame, buf in
    RW2 read as `MOV A, DTB:@RW2` (ours buf in RW0, dat in RW1, temp in
    the frame).
- Named longs in registers at -O 1 (ext util.c putBIN_lword, fifo.c
  fifo_pull_uint32_nocheck; gold probes p8 qe, qf):
  - NOLRANKRL2: a long NOLONGRANK keeps out of RL0, never shifted,
    multiplied, divided or op='d itself and live over no call: RL2.
  - NOLLEAFRL3: in a leaf function, a long RL0 is taken from by a word
    it meets: RL3.
  - NOLSHCNTA: a register count copied into RW4 for a long's shift
    (`1UL << (n - 1)`), the value loaded after: kept through A
    (`MOVW A, RW0 ; MOVW RW4, A`), not merged into `MOVW RW4, RW0`
    (a word shift's count, copied after the value is loaded, is merged
    in gold too).
  - Left open: fifo_pull_uint32_nocheck's parameter stand-in (gold
    RW1, the mask .cse in RW4; ours the stand-in in RW2, the .cse in
    RW1). Gold also gives a long RL0 over words in StrHexToLong (no
    calls; i and the parameter in the frame).
- NOBYTEADDT fixes found by the gate (eb96481): `ADD A, SYM` was missing
  from sizes.tsv (2 bytes assumed, 4 real), so a backward CBNE was
  taken as in range and FASM907 refused it (fl2 f8272 MEDIUM -O 1 up:
  E4541A Value out of range); now 4, as ADDW A, SYM. And a byte stored
  to memory keeps the pushed form for its value (`g2 = c + d`: `MOV A,
  _g3 ; MOV A, _g4 ; ADDW A`, probe leaf3 p_four): the rule is for a
  value left in A or a register.
- NOLEAFNLPS (ext util.c ctobits; gold probe p8 qh g1-g3): -O 1, a leaf
  function with one named local: that local, used in a loop, and a
  conditional's .lv temporary ranked before the parameters' stand-ins
  (`ctr` RW0, .lv RW1, `str` RW2); a stand-in the function writes
  (`x <<= 1`) offered RW6, RW7 after the low ones. Not with more named
  locals (corpus misc.c text_check keeps `p` in RW0, i and kana in the
  frame) nor for a stand-in only read (af.c rds_station_add_af leaves `v`
  in the frame). Left open: qh g4 (no named local: .lv RW0, the pointer
  copied to RW6 for the store, NEGW before the test), qh g5 (`*str++ =
  c ? '1' : '0'` reads .lv back after setting it).
- Open: the `for (;;)` top label of a function whose loop calls an
  inlined body with a loop in it, at -O 1 one number higher than gold
  (gold probe p8 qd m1; ext MXenZen SERv2 ser.c main). The DMA dump's
  `sprintf(...); puts(B_Out);` line 166 carries two line records in gold
  where every like line carries one (ext dma.c DrawDMAStatus): looks
  like an internal limit in the original. putch_'s wait loop has three
  line records before its BBC in gold when the file holds the pragma
  section block (probe p8 bl r2 against r4).
- receive_line forms (ext uart.c; gold probe p8 qj j1-j3, qk k1), -O 1:
  - NODEADIXNAMED: a named local's register as a dead index is stored
    through `@RWn+sym` as it is, not made the address with MOVEA first
    (`line_buffer[i] = '\0'` after the loop).
  - NOT4IDXST: a post-increment's copy in RW4 made the address of a
    store, the value one plain load: `MOVW A, #sym ; ADDW RW4, A` in
    place of the MOVEA (RW4 has no +d16 form; gold keeps RW4, not RW2).
  - NODOWLK: `do ... while (1)`: no second closing line before the
    break's label (NODOWL is for a tested condition).
  - NOACFIRSTB: a named word local kept over a call ranks before a
    named byte local set from a call's value, both used in a loop (gold
    probe p8 qn n1, n2, n4; i RW0, ch RW1).
  - NOPADDRV: `sym + i`, i a named register word, byte elements: MOVEA
    A, @RWn+sym (not for a CSE'd `.` index: af rds_station_clear).
  - Left open: qn n3 (two ifs breaking) has an extra `._LINE` at the
    loop's closing line.
- Wrong code fixed (callgen c16732, narrowgen n19848; both on master
  983f4c1 too, found by this round's batches):
  - NOVOLINAN: `x = gb = vg; return x...`, x kept in A and dead, the
    store became a statement and lost its ZEXT: x was vg whole. The
    narrowing store's widened value is now kept as a value (the
    NOVOLINA path). Gold: MOVW A, _vg; ZEXT; MOVW RW4, A; MOV _gb, A.
  - NORVCASTW: `b = (int)c`, b a byte register parameter, c a word:
    the narrowed-variable path wanted a Var under the cast and missed
    the double cast, so the register got the whole word. Now looks
    through a word-to-word cast (gold probe p8 qp g4-g6: MOV A, @RW3+8;
    MOVX when signed). Left open: qp g8, gold keeps b in the frame.
- Lines and order in loops leaving early (-O 1):
  - NOINVBRK2: a second `if (c) break;` to the break label an earlier
    one reached keeps its own line after the inverted branch (gold
    probe p8 qn n3).
  - NOINVCONTL: the last of a run of `if (c) continue;` keeps its line
    after the inverted branch; the earlier ones drop theirs (ext tcp.c
    tcp_mapsocket, both loops).
  - NOPPLBYTE: in a leaf function with loops, a read-only near pointer
    parameter's register copy ranks after a named byte local used in a
    loop, when they never share a statement (tcp_mapsocket: soc RW0,
    i RW1, tcpframe RW2; not rds_conv_text `s[i]`, nor misc
    text_check, where the parameter is written).
- Walking pointers and byte arguments (-O 1):
  - NOPSWALK: in a leaf function whose named locals are all bytes, a
    written near pointer parameter's copy stepped in a loop (`*p++`)
    goes before them (RW0), unless another named local, not compared
    in a test, is stepped (`++`, `op=`) there as often; a loop's
    hoisted address beside it may then take RW6 (gold probes p8 qs
    s1-s6, qt t1-t7; ext CAN.c GetCan0Data; not system.c strlen, a word
    counter, nor crc32.c, a long).
  - NOCZXCC: `(BYTE)(k & 0xFF)`, folded to `(1)(2)k`, k a register word:
    narrowed as `(BYTE)k`, ZEXT and all (ext Uart.c Send_Pkt; its order
    and gold's CSE of `nLen + 1` over a call left open).
- NOLHKFOLD (-O 1): a hoisted loop product read only as `&sym + lh + K`,
  the same K each time, gets K added where it is made (gold probe p8 qv
  v1, v2; ext CAN.c GetCan0Data/GetCan1Data, `_canm0.dtr[box].bytes[pos]`).
  Left open: qv v3, a store there (gold: address without the symbol in
  RW4, the value saved in RW5 over `p++`, the symbol added last); qv v4
  (`bytes[pos + 1]`, and pos RW0 before the walking pointer).
- Lead (inline parameters, ext fifo.c fifo_get_free_size and two more;
  gold probe p8 qu u1-u5): gold gives an inlined function's parameter
  copy RW5 when its result goes to RW4, and splits the outer parameter's
  range around the inline (u5: f in RW5 up to the inline, RW1 after).
- WRONG CODE fixed, NOLCINTRA: a long row (`.lc`) set inside a store's
  target now interferes with what the store's right side reads. Before,
  COMPACT `ti[i] = gb = r * 2; p->a = tb[i]` put the row in RL0 over r's
  RW0, so gb got i*2 (callgen c16845; on master too).
- WRONG CODE fixed, NOBUMPREST: `bump` from RW2/RW3 (where argument
  registers start) skips to RW5, and `unbump` came back to RW4, not RW2.
  Under -K SPEED, `helper_sum(a0[k % 2], 3)` made the address in RW4 and
  pushed RW2 (localgen l16974; on master too). Such bumps are now recorded
  and undone exactly.
- NOCSEFIRST (-O 1): two kept addresses of the same weight, both over
  calls and both outside loops: the one set first ranks first (ext appLED.c
  main).
- NOPSWALK widened: an index stepped in place beside a hoisted address
  (`pos + 1`) counts as a step; a compared byte local still blocks it only
  when stepped once (qv v4 is still open).
- Lead, loop-depth weights (patch kept as scratchpad wdlin.patch; gold
  probes p8 qa1-qa5, qx, qy, qz): for named locals, gold weighs a reference
  two loops deep at about twice one loop deep, not ten times (a2, a4, c1-c5,
  d3, d4, e1, e4, e5 all fit 10 x depth). But in corpus af.c
  af_demote_freq the stand-in `v`, read two loops deep, outranks `j` as
  10^depth says. Linear for every variable: ext O1 +1, KSIZE +1, O3 -1 (ser
  main), corpus -2 (af). Linear for named locals only: worse (asciitohex
  lost everywhere, corpus -4). Not adopted; the real rule is still unknown.
  Also seen: gold CSEs `i + add` across an inner loop's statements (qz),
  and leaves RW7 unoffered in HighDensPageWrite (qx x1).
- NOFPBOTH (-O 1): the far-pointer-first rule (fpn before tl) is not
  applied between two far pointers (a parameter's stand-in and a named
  one); their weights decide (ext bootloader.c erase). At -O 3 and above
  gold keeps the old order (RamRead/write), so -O 1 only.
- NODEADIXMV (-O 1): `MOVEA RWt, @VWr+sym` into a scratch, used once
  through @RWt, with VWr (a temporary, not a named local) dead after: made
  in VWr itself (gold probe p8 qb1 k3, `ti[v] = 3` after two reads of
  `ti[v]`). No ext change.
- Lead: SendFifoCanMsg (ext can.c): gold makes no stand-in for the byte
  parameter nCAN (read about eight times, compared, used as an index) and
  gives pM RW2; ours makes one. Probe qb1 k1-k6 does not reproduce it.
- NOLRMULSH (-O 1): a named long multiplied by a power of two counts as
  shifted for NOLONGRANK, so keeps RL0 (ext global.c StrHexToLong_R
  `sum = sum * 16`).
- NOPPLBIDX (-O 1): NOPPLBYTE also when the byte local and the pointer
  parameter share a statement, provided the byte is never the pointer's
  index and outweighs it (StrHexToLong_R `c = inputStr[i]`; corpus rds.c
  rds_conv_text keeps the pointer first, c weighs 20 to its 211).
- NOFARLPNEG: NOSUBNEG (a word less a constant, made long: ADDW #-k) only
  for a far element's index inside a loop; elsewhere SUBW as written
  (gold probes p8 qb3, qb4, qb5; corpus lcd.c, mod lcd.c lcd_init_cg
  `p[i - 1]` through a far pointer variable).
- Lead: qb5 p1-p3, p6: gold `ADDL A, #_t1` where ours goes through RL2.
- NOTHRRET (-O 1): a return's own jump to the exit, its value kept in
  the return register (ret_same, marked `\u{0}retj`), is not threaded
  through: `else { return sum; }` stays an arm of its own, `L_n: ._LINE;
  BRA exit` (gold probes p8 qb7 r1, r3, r5, qb8 t3; ext global.c and
  bootloader.c StrHexToLong(_R)).
- NOWBYTE (-O 1): in a leaf function with loops, a named word local that
  is a running total (`sum += x` in the loop) before a named byte local
  (gold probes p8 qb8 t1-t6, qb9 v1-v7). Set plainly (qb7 r5, r6): by weight.
  Open: qb7 r4 (i RW2 in gold, ours RW1), qb9 v8 (sum RW1, i RW5).
- Lead (-O 1, loops): gold makes `p[x + k]` (p a near pointer variable)
  as `t = p + x` in a register, then `@t+k` (gold probes p8 qc1 w4, qc2
  x1-x8, also k < 0). The temporary takes a register as a local does:
  RW4 in a leaf, i RW5, sum RW1 (x1); RW1 beside a call (x6). A tree
  rewrite `*((p + x) + k)` gets the code right but not the registers
  (codegen's scratch RW4 moves both locals out); no ext change, so not
  kept (patch in scratch lpreassoc.patch).
- NOGU2ARG (-O 1): NOGU2's exception (the only byte local read twice
  keeps its place before the only kept global address) not when one read
  is a call's argument (gold probes p8 qc3, qc5 i5-i7; ext uart.c
  irq_uart0_rx `IRQ_RX0(ch)`; corpus vol_msg, lcd_flash keep the local).
- NOTMPVARAC: a code temporary is not put in a low local's register
  before that local is set when the local lives over a call (gold probes
  p8 qc6 j5, qc5 i5; ext irq_uart0_rx's bit test temporary RW4). One
  function at every optimised level.
- Leads: qc5 i7 (`MOVW A, #LI; MOVW RW0, A` before a BBC, gold MOVW RW0,
  #LI); qb7 r4.
- NOLRANKCALL (-O 1): NOLONGRANK not applied in a function with calls
  to a long live over none of them (its own setting call aside) that is a
  running sum in the loop, `temp += dat` (gold probe p8 qc7 a1 against a2;
  ext ip.c ip_checksum). Without the running-sum condition it lost util.c
  putBIN_lword.
- NOFOLDSHL (-O 1): `x = e; x <<= k;` merged as `x = e << k` like the
  other constant ops, the count left uncast (gold probes p8 qc8 b1, b5,
  b6, qc9). Open: qc7 a1, the source `*buf++` and x in the frame: gold
  keeps the two statements, the store dropped, A carried with a ZEXT.
- Ext loss checks now against a fresh master baseline (TAG m1), not w2:
  w2 hid the loss of a function gained earlier in the round.
- NOLPSTWO (-O 1): a long parameter's stand-in that meets two or more
  narrower stand-ins weighing as much gets no register pair: RW0 and RW1
  go to them (gold probes p8 qd2 k2-k4; with one, qd3 l1-l5, the long has
  RL0). No ext change. Open: qd2 k1 and ext bootloader.c CAN_buffer_ (three
  bytes, a word and the long: gold gives only the bytes, RW2 RW1 RW0, and
  the word not RW6), qd4 m2-m4 (stand-in tie order: m3/m4 bytes before
  the word; m2 `c, n, b, a`).
- Lead: sbrk (ext dynamicmem.c): gold keeps `brk_siz + size` (a static
  plus a parameter) as a block CSE over an `||` and for `brk_siz += size`
  (gold probe p8 qd1 e1-e5).
- Quirk: DrawDMAStatus (ext dma.c) has `._LINE 166` twice before the
  puts of line 166 only; the ten blocks around it are alike. Not chased.
- NOADDRCSE (-O 1, cse_addrval): a static or global array whose address
  is only ever passed about (no element reached through it), taken two to
  four times, the first time in a statement of the body's top level and
  not under && || ?: : kept in a temporary set at that first use, `MOVW
  A, #sym; MOVW RW0, A; PUSHW A` (gold probes p8 qd6 r1-r8). Five and up
  are cse_globals' (kept from entry); a first use in an if's test is kept
  from entry too (qd5 q1, q3, open). No ext change; corpus bus_poll and
  cl_send, ext DrawUartReg, CRC, arp_init lost before those limits.
- Open (qd5 q2, ext bootloader.c parse_cmd): gold indexes `cs[i]` through
  the symbol (`@RW1+LI_1`) when i is in a register and keeps the address
  only for its passed uses, set late; ours keeps it from entry and indexes
  through it.
- Wrong code fixed (NOFPRHSCALL): large model -O 1, `*q++ = call(...)`
  with q a far pointer in the frame and the value from a call: q was
  stepped first, its old value kept in RL2 over the call and the store
  made through RL0. Found by the gate's cg set (c83 f0) once NOLPSTWO
  left q in the frame. NOFPRHS1's form now takes a call on the right too:
  the value first, kept in RW4, q into RL3, the store, q stepped in the
  frame (gold probe p8 qe1 f0, run with run2L.py, the large model).
- NOPINCSTW (-O 1): `*p++ = v`, p a word pointer in a register: the store
  through p, then `MOVN A, #2; ADDW RWp, A` (gold probes p8 qd8 t1-t8).
  Open (qd7): copy loops of far pointers set from constants; gold keeps
  `BRA` to the test for a constant first trip there and orders i, dst,
  src.
- NOGDSEMEM (below -O 4): a store to a plain member of a global struct,
  the same member (place and size) stored again along straight code
  before anything reads the struct: gone. Stores to its other members,
  bit fields' too and at any depth, pass if their values do not read the
  struct or through a pointer; a volatile read or `g++` in them is no bar,
  a call is (gold probes p8 qe3 w1-w9, qe4 x1-x5, qe5 y1-y5; ext NDD21.c
  InitNDD21 `Ndd.Timer = 0` at lines 59 and 69). Open: a member of a
  member as the target (qe4 x6, `s.info.word`).
- NOLHDISP2 (-O 1): a hoisted row read with two displacements (`&g + .lh
  + y + d1`, `... + d2`): two rows, `.lh1 = x + d1, .lh2 = x + d2`, the
  product x made once and kept in RW4 by codegen (no variable of its
  own); the loop's set-up still counts as rows only (ginit, only_lh).
  The pair may take RW6/RW7 in a leaf too (NOLHPAIR67). ext InitNDD21
  exact with NOGDSEMEM; probes p8 qe2 v1, v2 have the code but not gold's
  registers (gold: i RW1, j RW5 or RW0, the second row RW2, the first
  RW6; ours give i RW6 in v2), v5 (int rows, a scaled index) open.
- Lead (qe2 v3, v1): an inner loop's counter in RW5 with RW0 unused, in a
  leaf whose row address goes through RW4.
- NOGDSEMEM2: NOGDSEMEM's target a member of a member too (`s.info.word`),
  its place the offsets summed (gold probe p8 qe4 x6).
- NOLPSTWOL (-O 1): NOLPSTWO counts narrower named locals as well as
  stand-ins (ext dma.c DMA_change_BAP_restart: the byte parameter nCH and
  the local pDmaDescr_t, weight 6 each, beat the long adrBAP's 4; the long
  now in the frame as in gold). No ext change alone; probes qd2-qd4 as
  before.
- Lead, tried and set aside (patch $S/bitcse-full.patch): SETBIT and
  CLEARBIT (`x |= 1 << n`, `x &= ~(1 << n)`) kept across statements.
  Gold probe p8 qe6 z1-z6: `1 << n` kept when used twice or more, `~` of
  it in a second when that is used twice and the plain too, only `~(1 <<
  n)` twice: that kept; n read into the temporary's own register, then
  RW4 for the shift. In the leaf DMA_change_BAP_restart gold keeps them in
  RW5 and RW4 (probes: RW0, RW1) and stores to the volatile non-__io DER by
  the load form; ours left the temporaries to the leaf scratch moves (no
  symbol). No ext gain at the point reached.
- NOCARRYSHL (-O 1): `d = *p++;` (a byte, p kept), then `d <<= 8;` on a
  line of its own, d a word: not folded (NOFOLDSHLSE: NOFOLDSHL skips a
  value with a side of its own); the first line reads and steps, the
  value left in A, no store; the second line `ZEXT; SWAP` and the store
  (gold probes p8 qe8 c1-c7; ext ip.c ip_checksum_buf exact). Open: qe8
  c2, c7 registers (gold: d before the pointer's stand-in), c5 (`*p++` of
  a word shifted by 8: gold reads its low byte only, `p++` dropped).
  NOCARRYSHL at every optimised level (gold the same at -O 3, its
  unrolled copies each `MOV A, @RW0; INCW RW0; ZEXT; SWAP`).
- Build failure fixed (NOSHL8RW, from -O 1 where NOCARRYSHL does not
  take it, and -O 3 up before): `d <<= 8` of a word in a register read
  its low byte by `MOV A, RWn`, which has no such form (E4535A). Now
  `MOVW A, RWn; ZEXT`. Found by behaviour tests csh1-csh3 (the checksum
  idiom); not from gold, no probe of its form there yet.
- NOPMULSTEP (-O 1): a named pointer only stepped in a loop (`p++`,
  `p += c`), never set there whole, is not weighted up as a pointer
  temporary, unless a byte local is used in a loop (gold probes p8 qe9
  e1/e4, qf2 h4, qf3 m1-m6, qf4 n1-n5; corpus md_rx_d `char i`; ext
  arp_init, tcp: set whole in the loop, weighted).
- NOOLKSTEP: a pointer set to a constant before a loop that the loop
  steps still counts as another live local: the jump to the test kept
  (gold e1, e4, h4; e3, only read: not).
- Open: qf4 n3/n5 `p = (int *)ub` by A (gold `MOVW RW0, #_ub`); qe9 e3
  (16), qf3 m5 (19): a pointer set to a constant only read in the loop.
- 9.67 reference (the third corpus, private; gold
  rebuilt with V30L10: the decomp's build/ held V30L13 output). -O 0,
  start 1860/1875, 60/66 files. Bit-field stores (both levels):
  NOBFINV32 (a word field's clear mask printed as `~mask` in a long:
  `#-65535`), NOBFRS0 (a field to bit 15: `MOV R0, #0; LSRW A, R0` kept,
  R0 then taken), NOBFSWAP8 (an 8-bit field placed from a word just
  read: `MOV A, mem; SWAP`), NOBFBYTEW (a whole byte of a plain int field:
  value, byte store; constant through A; I/O or volatile: as NOBFBYTE)
  (gold probe p8 qf7 b1-b7; cansig sig_speed). NOCASTADDRRV: `p = (int
  *)ub` straight into the register (qf4 n3, n5).
- 9.67 open: `._FILE` order breaks reverse-inclusion in rpt.c (stddef.h
  last; deterministic, the name `rpt.c` alone does it: any other name
  normal) and timer.c (the temp name first; that one run's temp name);
  a hash of the names, not found (sum/djb2/sdbm/elf mod 2-4096, full and
  base names). cannm nm_timers: `if (NM_IS(f) && --x == 0)` takes one
  label more in gold (drift in nm_states). can info_draw_value; candrv
  (11 functions).
- 9.67, -O 0 (gold probes p8 qf9 c1-c7, qfa d1-d9, qfb e1-e11, qfc
  f1-f10; candrv.c): NOMODDIV (`v % 1000 / 100`: the remainder left in
  its register, the divisor in the next); NOKADDR0 (a store through a
  constant address below 256 or displaced: the address worked out, the
  displacement `MOVN A, #d; ADDW A` or `ADDW A, #d` past 15, into RW0,
  the value, a constant past MOVN's (byte) or a byte's (word) range as an
  immediate; reads the same through @A; a compound op's address past the
  direct page `MOVW RW0, #k`); NOKBASEIX (constant base plus a computed
  index: the index first, then `ADDW A, #k`, or `MOV A, #k; ADDW A` below
  256); NOVOLRMW1 (a compound op on a volatile word through a register,
  the value worked out: the old value read into the next register first).
  Behaviour test csh4. Open: `g = (unsigned int)(vu16 *)0x3A00` through A
  (parser folds the casts away; qfb e7, candrv isr_v11/v12).
- NOLOGASGLBL: the second operand of && or || setting a word (an
  assignment, ++/--; optimized, a prefix one only; not the optimizer's
  temporaries, which lost the whole 10.01 corpus at -O 1) spends a label
  number (gold probes p8 qfd g1-g10, qfe h1-h16 at -O 0 and -O 1; 9.67
  cannm.c nm_timers). Open (qfe at -O 1): the line again before such an
  operand made DWBNZ or INCW; `(w = w - 1) == 0` not made DWBNZ.
- NOSEPTR0 (-O 0): `*d = v`, d in the frame or a global, v stepping or
  setting something (no call): d into RW0 first, v after, stored through
  it (gold probe p8 qff k1-k9; 9.67 candrv.c can_unused_copy). Open: k7
  `*d = s[i++]` (s into RW1 too, i++ in RW4).
- NOASMLONG: a branch over an inline instruction long (the original
  knows no size for it; qfg a1-a5, qfh b1-b4, either level; 9.67
  can_int_disable). Open: -O 1, two or more `__asm` closing an if's
  block: the line again before its label (qfg a2-a4).
- NOKPTRINT (-O 0): `(unsigned int)(vu16 *)0x3A00` kept a conversion by
  the parser, stored through A (qfb e7). 9.67 now 1874/1875 (open:
  candrv isr_v11 orderings; the
  `._FILE` order in rpt.c, timer.c).
- NOPIXSE (-O 0): `p[i++]`, p in the frame or a global, the index
  stepping something: p into the next register first, the index after,
  added from registers (gold probe p8 qfi m1-m6, qff k7).
- NOVOLSEXT: a volatile unsigned byte made signed: MOV, then EXT (qfl
  e1, e3, e7; either level).
- NOVOLCMPD (-O 0): a comparison whose right is a volatile word through
  a computed address: that word read first into a register, `MOVW RWn,
  @RWn+d` (qfj c1, c3, c5, c7). NOVOLCMPIX: the left a volatile variable
  or a near array at one: the variable into RW0 first, the element read
  `@RW0+_sym` after (qfk d1-d4; open: d5, d6, d7).
- NOVOLAF (-O 0): call arguments kept only for a volatile read: only the
  volatile variable read first (any where a later argument reads one;
  otherwise only a word variable, an element read, or a byte array's
  index), the rest in its turn (qfm g1-g7, qfn h1-h8, qfo i1-i9; open
  i5). 9.67 isr_v11 down to the compound `|=` at a volatile index: the
  right's volatile variable read into the next register once the left
  index is made (qfp j2-j4, j6); the union member form j1 differs again.
- NOLLTOPBRA (-O 1 up): a jump back to a loop's top, a line between
  it and the label it falls into (`for (;;) { while (..); .. }`): to
  the top itself, not threaded (gold probe p8 qfu u1, u2). Open, the
  inlined forms (ext pul.c, ser.c main, label-only): a `for (;;)`
  round an inlined body starting with a loop numbers its label after
  the body's (qfu u3, qft t6); an inlined `if ((a && b) || c)` numbers
  its true label after the && one (qfu u4; since NOINLORT, below). Open too: -O 1, an if arm
  falling to the end closed by two `__asm` lines: the last one's line
  again before the label; a loop body so: that line, not the test's
  (qfr b1, qfs s2, s4, s6; rare: none in the corpora).
- NOLCKPTR (-O 1 up): a near pointer local set once to a constant
  0x8000 up, only read: the constant read at each use, the pointer gone
  (gold probe p8 qe9 e3, qfv v1, v3, v4, v6-v8, qfw w5, w6). Open: below
  0x8000 gold reads the constant too but keeps the dead store to a
  register (shared with the loop counter) and the jump to the test (qf3
  m5, qfv v2, v5, qfw w1-w4, w7, w8); we leave the pointer as it was.
- NORVARGX (-O 1 up): a byte register local passed as a byte argument
  of the other signedness: its word is extended as its own type, so
  ZEXT (EXT) again after `MOVW A, RWn` (ext opentcp arp.c arp_find
  `arp_send_req(i)` with `INT8 i`; gold probe ag2_a f1, f3, f5, ag2_b
  f1-f5, f7), explicit cast or not; an argument kept over a later
  one's call too (ag2_c f1-f4). Same signedness, word parameters and
  frame or global bytes were already right (ag2_a f2, f4, f7-f9).
  NOHX7FREE: a scratch word held over a call of the program's own goes
  to RW7 only when RW0 and RW1 are both locals'; otherwise the first
  of them free, as the allocator gives (ag2_e f1, f2, ag2_f f3; the
  ZEXT broke the `MOVW RW1, RW0` copy that had hidden this). Open,
  seen while probing: ag2_a f6 (MOVEA RW4, @RW1+_tab where we add
  through RW7), ag2_a f9 (gold drops a store through a pointer to a
  dying local), ag2_f f4 (three nested int counters kept in registers).
- -O 1 up, labels in an inlined copy, numbered more as gold places them
  (gold probes pa1 ag1_a-ag1_e, ag1_h, qfu u4, qft t6; ext MXenZen PUL
  pul.c and SERv2 ser.c main now exact, DIOv2 closer): an if whose test
  is an || has its then label numbered once the test is made, in the
  place of the chain's spare (NOINLORT; qfu u4); a while or for's exit
  numbered where placed, at its end (NOINLLEND), and its test's label
  (and the unused one after it) after its body's labels (NOINLWTEST); a
  do-while's exit numbered where placed (NOINLDOEND); a lead two chains
  down takes its spare as any, not owed to the end (NOINLDEEP); the
  label before a copy holding a loop, `for (;;) { copy(); }`, is the
  copy's base+1, not base+2 (NOINLTOPLP). Still open: a copy starting
  with a loop inside `for (;;)` or `while` (pa1 ag1_i f1-f6, qfu u3, qft
  t6: gold's loop label is the copy loop's test label, placed after its
  first line; the line markers differ too); a break out of a loop in a
  copy (ag1_h f7: gold jumps to the copy's exit, and numbers one label
  fewer in the body); `while (ia) { d9(); } d9();` (ag1_c f9) and a
  copy ending in an if followed by another copy (ag1_c fa, p8 s1).
- -O 1 up, inlined copies, more as gold numbers and marks them (gold
  probes pa4 ag4_*, pa1 ag1_c fa, ag1_e f5-f8, ag1_h f5, f7, f8, ag1_i
  f1-f3, f6, f7, p8 qfu u3, qft t6, s1 m2, k4-k9, r1-r3, q19 m1).
  General, not only copies: a loop's entry jump at the function's start
  is not threaded, `for (;;) { while (c) h(); }` keeps its top label
  (NOTHRFALL0); an endless loop's continue label after an inner loop's
  exit, its jump back next, keeps the line on both sides (NODUPEXFR).
  Copies: the closing line past an endless loop's jump back only for a
  copy ending in a plain statement, not a loop or an if-else (NOIELOOP),
  a do-while's in place (NOINLCLDO); in a while's or a for-with-test's
  body the closing line in place (NOIEWHILE), a do-while's past its test
  (NOIEDO), and the body's label not aliased into the copy (NOINLWALIAS);
  a void copy with no arguments set has its call's line once code comes
  before it: at its start if it holds a loop, past the test's first jump
  not going on to more of the test if it holds an if, at its end if
  straight (past an endless loop's jump back with its closing line), and
  a while ending in such a copy has no closing line before its test
  (NOINLCALLN, NOINLCALLW; not first in the function or in an endless
  loop's body); a jump's merged tail not back past a copy's start
  (NOXJINL; `h(); copy();`, the copy `while (c) h();`); an endless loop
  whose body starts with a copy starting with an empty-bodied while:
  the while's line and entry jump gone, the top the while's body label,
  the jump back to its test, the line twice past the test's first jump
  once; with a do: the top the do's label, its line gone (NOINLFTOP); a
  loop last in a copy left by a break: the break to the copy's exit, the
  labels after it one lower (NOINLBRKX); otherwise a loop's break label
  in a copy numbered after its exit (NOINLBRKL); the label before a copy
  with no loop reached by jumps from before it (`d(); d();`): the copy's
  highest label, that one the copy's first (NOINLJLAST); a copy's if
  whose || chain's own label is taken by an && in it: the then label
  numbered after the leads (NOINLORAND). Still open: `(a && b) || c` in
  a copy after a while (ag1_c f9: gold numbers it from base+2, then
  before lead); a copy starting with an empty-bodied while followed by
  more in `for (;;)` (ag1_i f5: its closing line past the jump back);
  `for (;;) { while (c); }` and `for (;;) { do h(); while (c); }`, plain
  or inlined (ag1_i f4, pa4 ag4_dd): gold drops the test, both ways
  going to the top; a copy in a for with a step (pa4 ag4_w f5, ag4_wm
  f6); a copy ending in a switch in `for (;;)` (ag4_ie f8); a switch's
  break in a copy's loop (ag4_bk2 f5); `(a && b) || (c && d)` in a copy
  missing a line (ag4_ao f4); `for (;;) { h(); copy(); }` with the copy a
  while left by a break, a line short (ag4_xm f2).
- NOIXVOLPRE (-O 0): `sym[i] op= r` (and `p[i]`, a frame array's), r
  reading volatile variables: each read first into a register of its
  own once the index is made, before the element's address (MOVEA into
  the register after); a variable whole or a right operand the
  operation's register, one indexing a byte array the element read
  `@RWn+_sym` (RW4 up: `MOVW A, #_sym; ADDW A, RWn; MOV A, @A`); a
  register read for the last time takes the next value kept (p8 qfp
  j2-j6, pa3 ag3_a, ag3_b). NOVOLIXGEN: a volatile element (a plain
  array's, or a volatile global's member array's, its type not marked
  so) with any + & | ^ operand: the element read into a register, the
  operand's volatile reads after, the address made again, the operand
  worked out, the element's register the operation's (ag3_c;
  NOIXVOLUN, an element so under ~ or -, c14; 9.67
  candrv.c isr_v11, now 1875/1875). NOMARRPTR: a global's member array
  at offset 0, `g.m[i] op= v`: g's address held like a pointer (qfp
  j1, ag3_b, ag3_d). NOGMXA0: NOGMIX2's word at offset 0 read `MOVW
  A, @A`; NOGMXK: a constant past 15 the immediate; NOGMXV: past
  offset 0, a volatile word read first into RW4, stored through RW5
  (ag3_e, ag3_f). NOIXSXLD (every level): a signed byte element read
  MOVX in `sc[i] op= v` (wrong code before: `>>=`, `/=` worked on the
  byte zero-extended; ag3_h, ag3_i, ag3_g). Open: a narrowing cast on
  the right (`(unsigned char)vw`, ag3_b b12); a byte member array past
  offset 0 (ag3_c c13, ag3_d d12, d13, ag3_f f3-f9); a float member
  array (ag3_d d5); `vs[i].b[1] |= 4` (ag3_j k5).
- NOARRBFOLD (-O 1 up): a member of an element of a global's member
  array, `s.arr[i].y` (`*(&s + i * k + 32)` under the member): the
  array's own offset folded into the symbol (`ADDW A, #_s+32`, `MOVEA
  RW4, @RWn+_s+32`), only the member's offset left as the displacement,
  also in a loop where NOFOLDLOOP keeps it (a plain `s3.q[i]` keeps the
  whole offset there as before) (pa6 ag6_c, ag6_d f6/f8, ag6_e f1-f7,
  ag6_l k1, k3, k4; ext can.c setup_can0/1 closer, still the allocator's
  RW7). Triage of the 165 ext -O 1 misses (pa6 fd3.txt): 27 register or
  frame-slot names only, about 40 a parameter or global address loaded
  at entry, about 30 a local spilt to the frame, the rest mixed (a few
  line records, two branch lengths). Open leads: an element read again
  and dereferenced, `if (t[i]) { if (*t[i] > 0) (*t[i])--; }` (ext
  Timer.c TimerService): gold keeps the element's value `t[i]` in a
  register, not the scaled index (ag6_f, ag6_g f1, f4, f8); a long
  element stored as a constant then read, `w[i] = 1; g = w[i]`: gold
  reuses the constant (an int element is read again) (ag6_m m1, m3,
  m6); a long element read at a kept row: gold `MOVEA RWn, @RWn+_w;
  MOVL A, @RWn` (ag6_l, ag6_m m4); `if (c() != 0) break;` in a switch
  arm: gold drops the break's line where we keep it (ag6_h, ag6_j) but
  keeps it in a loop when the arm ends in a return (ag6_i f3, ext tcp.c
  tcp_poll).
- NOGMXB (-O 0): `g.m[i] op= r`, m a byte array past g's start, as
  NOGMIX2's word: g's address in RW0, the index in RW1 (a word index in
  memory `MOVW RW1, _w`; a constant in the index added to it, NOGMBIK),
  the element's address into RW4 and again into RW0, read `@RW0+d`,
  stored `@RW4+d` (past +127 through RW3); a right side worked out in A
  alone (tried, then taken back) made before the element is read, `-`
  then `SUBW A; NEGW A`; a volatile variable read first into RW4, the
  store through RW5 (a volatile word narrowed to a byte read whole and
  narrowed where used, NOGMBNAR); a variable shift's count via RW1 into
  RW4, store through RW5; a statement x++/x-- and a byte division (DIVW,
  MODW) read at `@RW4+d`, stored at `@RW0+d`; an element of a volatile
  struct (its type not marked so) likewise, a constant or A-alone right
  side only (NOGMBVOL). NOGMXW: the same form for a word past the start
  where NOGMIX2 does not apply (`ORW A, @RW0+d`, `MULUW A, @RW0+d`,
  shifts, a volatile byte or narrowed word read first). NOESVOL:
  `vs[i].b[1] op= k`, vs an array of volatile structs: read at RW4's
  address, stored at RW0's. NOIXNARV: `sym[i] op= (unsigned char)vw`,
  the volatile word read whole first, `MOVW A, RWn; ZEXT` where used
  (gold probes pa3 ag3_b b12, ag3_c, ag3_d d12, d13, ag3_f f3-f9, ag3_j
  k5; pa5 ag5_a-ag5_g, ag5_k). Open: a call on the right (pa5 ag5_a a24,
  ag5_b b24); a volatile struct's element with a volatile right side
  (pa3 ag3_c c13, the NOVOLIXGEN form past offset 0); a float member
  array (ag3_d d5); a member array of a nested struct (pa5 ag5_g g5).
  -O 1 differs on the same shapes and is not done: gold makes a member
  array's element `sym[i + d]` (`MOVEA RW1, @RW0+_g`, the displacement
  added to the index, `ADDW A, #d` past 15) where ours folds it into the
  symbol and works on memory (`OR @RW0, A`, `DEC @RW0`); the optimized
  path is chosen before indexed_rmw (pa5 ag5_q q14, q17-q20, q30, ag5_p
  p4); plain `ba[um] op= k` at -O 1 also differs in a file without a
  kept index (ag5_p p1, p6, p8).
- NODISP8MV (every level, wrong output): `@RWn+d` from RW4 up takes a
  byte's displacement only; a larger one after `MOVEA RWn, @RWm+sym` is
  added to the MOVEA's symbol, and a later `MOVEA RWn, ...` not reading
  RWn counts as setting it again (disp8_legal knew only `MOVW RWn, A`).
  Before: `ADD @RW4+252, A`, which the assembler refuses ("value out of
  range"): `gb.big[i + 250] += 7` next to a volatile struct's element at
  -O 1, found by the csh6 behaviour test. Gold's own form here is the
  `sym[i + d]` one (agent probe c6b f1-f6), still open.
- NOSAMEBODY (-O 3 up, not -K SIZE): `while (1)` made as `for (;;)`
  now hands on the body itself, not a copy, so the maps keyed by its
  statements still find them (wrong code before: a switch in the loop
  lost its case labels, `BEQ` with no target and every arm dropped; pa7
  ag7_a, ag7_b; ext opentcp demo main). NOGSTEPK (-O 3 up): a while
  whose test steps a plain local set to a constant earlier in the block
  (`cnt = 6; while (cnt--)`, `t = 0; ... while (a && t++ < 0xFFFF &&
  b)`): in the entry test the step becomes the stepped value's setting
  (`MOVN A, #5; MOVW RW0, A`), its comparison known to pass; when it is
  the test's first operand the setting before is dropped, its line kept;
  a later operand gets the line a step would. A byte counter so folded
  keeps no `.pd` copy (NOPDTMP), the bottom test `MOVW A, n; DECW n;
  NEGW A` (ag7_f, ag7_g, ag7_h1-h12; ext Timer.c InitTimerService,
  add_timer, del_timer in both alex262 trees exact, CANx_SendMessage(_R)
  six to label-only). NOVOLRL (every optimised level): a volatile
  global read just after it was stored is read again, as gold does
  (wrong code before: `vv = 2; if (vv == 1)` compared the 2; ag7_w f,
  h, k, ag7_v h). Open: `--cnt` tests (a DWBNZ loop, ag7_h3); a fold
  past an earlier operand whose variable is not read after the loop
  drops the setting in gold (ag7_g b4); a first test known to fail drops
  the whole loop (ag7_g b6); a counted while unrolled whole (ag7_g b1).
  Triage of the -O 3 ext misses (pa7 o3only_cls.txt): of 282, 142 code
  misses also miss at -O 1; of the -O 3-only ones about 41 mixed, 33
  label-only (drift from an earlier function), 16 line records only, 8
  a loop of unknown count unrolled by 16 (`MOV A, #16; CMPL`, fwait2,
  Div10, ip_checksum_buf), 7 register or frame names only, 12 this fold.
- NOSHCLASH (far data, every level, wrong code): `g.w[i] >>= n` (and
  `<<=`), the element's address in RL0: the count was put in "the
  register after the address's", which for RL0 fell back to RW0, the
  address's own low word, so the element was read and stored through a
  wrong address (csh6 t2, COMPACT and LARGE; master too). Now as gold:
  the element read, then `MOVW RW4, n`, the shift by R0.
- NOINLCALLP (-O 1 up): NOINLCALLN's "code comes before the copy" needs
  a statement's marked line before it, not only the entry's global
  address loads (`MOVW RW0, _pTBTCount` ahead of main's `init();`):
  ext MXenZen pul.c, adc.c, tbt.c main exact again at -O 1 and -K SIZE
  (lost with NOINLCALLN alone); pa4 probes unchanged (153 exact).
- -O 1 up, `sym[i] op= r` at a global's array (gold probes pa5 ag5_q,
  ag5_p; pa8 ag8_c, ag8_d, ag8_f, ag8_h, ag8_k, ag8_m; -O 3 and -K SIZE
  checked too). NOIXDO1: a member array's element, any displacement, a
  word's too, as `sym[i + d]` (the displacement added to the index, `ADDW
  A, #d` past 15), not at an index in a register nor in a loop (gold works
  on memory there); NOIXBINCD: a byte's postfix x++/x-- so too; NOSOKADD:
  `i + (&g.m + k)` read as `sym[i + d]`; NOIXKFOLD: `(i + k) * s` as `i * s`
  displaced by k * s; NOIXSUBB: a byte less a byte variable `MOV A, _v;
  SUBW A`. NOIXTWICE: a byte array's element at a plain variable's index
  (global or frame, not a register): the address summed twice (`MOV A,
  _i; ADDW A, #_ba`, a word index `MOVW A, #_ba; ADDW A, _i`), once kept
  in RW0, the element read `MOV A, @A`, stored `@RW0`; also in loops,
  where a member array's (displacement up to 127) is kept in RW4 and read
  through RW5 at the displacement, and a constant subtracted is added
  negated (`ADDW A, #-k`; not at -K SIZE at a word index); a constant
  multiplier through RW1, a variable count through RW4, a volatile
  variable read first into RW0. NOIXVOL1: a member array's element less
  or combined with a volatile variable: the index into RW5, the variable
  into RW1, the address summed twice from RW5, kept in RW4. NOIXCALL1: a
  call the right side: the element kept in RW1, the call's value in RW4,
  the address `MOVEA RW0, @RW0+sym` after it. Open: `ba[i] op= gf()` and
  `/=`, `%=` at a plain index (ag8_d d20, d24, ag8_f f19); a volatile
  right side at offset 0, the allocator's RW4 for RW0 (d19); a register
  index in a loop (ag8_c c4-c6); `w[i] = w[i] + k` (c18); a global's
  address hoisted into RW0 in a loop where gold reads it plainly (ag8_h
  h9, ag8_m m3).
- NOBFLQK (-K SIZE): a logical value (`&&`, `||`) stored to a bit-field
  member through a pointer: no `.lq` copy of the pointer at all (not the
  late copy of NOLOGTMPK, which stays for other members); the store is
  made through the pointer's own register, and a following test of the
  same field reuses the stored byte from A (`ZEXT`). Gold probes pa11
  ag11_bf1, ag11_bf2 f1/f5, ag11_bf3 f1/f8; ext appLED LED_POS_1..5 now
  exact at -K SIZE. Left: the register order of `.lv` against the
  pointer parameter (RW0/RW1, RW4/RW5) in several of the same probes, an
  allocator choice.
- NOBCSOK (-O 1 up, wrong code since NOSOKADD): byte_call_store, a byte
  element stored from a call: (a) its `i + k` split took the address's
  own `&g.m + k` for the index, so `tb[i + 1] = nb(r)` lost `i`
  (`MOVW A, #_tb+1`, then `@RW0+_tb`); a pointer operand is no index now;
  (b) in its one-register form the displacement is in the index already,
  as the store has it, but the read added it again (`s[0].t[i & 3] ^=
  nx(r)` read at `_s+8`). Found by the gate's cg set (c48, c97, c165,
  -O 1 and -O 3); 72/72 right after.
- NOUNRLONG (-O 3 up, not -K SIZE): `for (i = a; i < n; i++)` with a
  long counter and bound unrolled as the word one (eight copies while
  eight are left, entered with sixteen, the rest one at a time): the
  counter's `SUBL A, #8` compared in A (`CMPL A, #8`; BNC, BGE signed),
  the remainder's step `DECL`, the counter stepped in each copy (no
  `i + j`), a start past 0 as `n + -a` made whole (`MOVX A, #-5; EXTW`;
  wrong code before the fix in the first try: `n + 0xFFFB`). NOSUBUNR
  (-O 3 only; from -O 4 gold sums the copies' steps): a while counting
  a word or long down by a constant step, `while (v > k)` or `v >= k`
  with `v -= S` or `v--` anywhere in the body's own statements, v read
  nowhere else: the count worked out first, `(v + S - 1 - k') / S`
  (k' = k for `>`, k - 1 for `>=`; the constant wrapped to v's size, a
  long's first; LSRW/LSRL for a power of two unsigned, DIVUW, DIVW,
  DIVUL otherwise). Gold uses this count even where the C loop wraps (an
  unsigned v and S > k' + 1, e.g. `while (x > 0) x -= 2;` with x odd runs
  once, not for ever; a signed v near its top overflows the sum): ours
  the same. NOGWUNR: an unrolled while's statements weigh nine for the
  globals kept in registers, as a for's. NOUNRPINC: a near pointer
  stepped by `p++` once in the body (not under a condition, nowhere else)
  read at `@RWn+o` in the copies, stepped once after them (`MOVW A, #16;
  ADDW RW2, A`); stepped twice, left as it is (gold does). NOWSUM (-O 3):
  an unrolled while's `t += e` (t a word or long local read nowhere else,
  e calling nothing) split into seven partial sums as a for's. NODIVFIRST
  (every level): an unsigned word division or remainder whose dividend
  is worked out (not a variable, nothing called) makes it first; a plain
  divisor then read into the next register, A kept, else the dividend
  kept there and the divisor in the one after (gold probe pa9 ag9_k2 at
  -O 0 and -O 1). Gold probes pa9 ag9_a, ag9_c, ag9_f, ag9_i, ag9_m,
  ag9_n, ag9_o, ag9_p; ext fwait2, wait_, CRC exact at -O 3, -O 4, -K
  SPEED, OstatokDiv10's code exact at -O 3. Open: the remaining diffs of
  these loops are register choices (.g against a local, RW0/RW1 swapped;
  a leaf's RW4/RW5; a parameter left in the frame where gold takes RW6;
  Div10's x promoted where gold keeps it in the frame, its ._FPARAM; the
  partial sums placed before a framed named local); `i <= n`, a for
  counting down, a variable start, `while (i < n)` up, an empty body and
  a char counter are not unrolled; at -O 4 gold folds the copies' steps
  (`SUBW RW1, #80`, `ADDW _g, #8`); gold drops a store repeated in every
  copy (`gc = 1`); a long index into a byte array adds `p` first (also
  at -O 1); a for calling in its body is made again rolled when a
  temporary finds no register (NOTCLASH; pa9 ag9_b h2), and
  HighDensSequentialRead's (an if/else calling) is not planned at all
  (cause not found, ag9_b h1).
- NOBRKSIDE (every optimised level): `if (c) break;`, the branch
  inverted over the break's jump: the break's `._LINE` is kept after
  the branch just when one side stays in the innermost loop around it
  and the other leaves it (a switch's break whose arm then returns, a
  loop's break whose code goes on round); dropped when both stay or
  both leave, so always in a switch outside any loop, whether the test
  is a call or not and however the arm ends (pa10 ag10_a, ag10_b,
  ag10_h, ag10_i, ag10_j; ext tcp.c tcp_poll's three line records,
  GetPak_Uart in both alex262 trees closer). Left: gold drops a global's
  store that a later one overwrites with no call between (`h = 1;
  break; ... } h = 7;`, then the empty if's test too; ag10_b s4, s7,
  s9); a `case 2: ...; break;` last arm with code after the switch
  (ag10_a fN*); a loop break before a return (ag10_b s11).
- NOELVAL (-O 1 up): an element of a global array at a computed
  index (`tm[i]`, `st.timers[i]`), a word or near pointer, read in an
  if's test and read again in its arms before any store or call: its
  value kept from the test in a temporary (`.cev`), so the scaled index
  is no longer made twice (gold `ADDW A, #_tm; MOVW A, @A` once). Gold
  forgets the value at any store (a global's, through a pointer, the
  element's own) or call: `g = *tm[i]; h = *tm[i]` reads it again; a
  nested if's test and arms still see it (pa10 ag10_d p5, p12, ag10_e
  q1-q6, ag10_g f2, f7, ag10_n n4, n6). NOIFPVOL: NOCSEIFW's kept value
  (`if (*p > 0) (*p)--;`, the step from the value read) not for a read
  through a pointer when PTR_VOL holds (a non-static volatile or `__io`
  object declared anywhere in the file, before or after, used or not;
  avail's rule): gold then `DECW @RW0` (pa10 tm/ag10_x, ag10_z0-z5,
  ag10_w1). Ext Timer.c TimerService (both alex262 trees) now differs
  from gold in the allocator's register order only (i RW0 where gold
  has RW1). Left: the allocator's order of `.cev` against the index
  and the kept `*E` (ag10_e q3, q5, ag10_g f1; ag10_f f1-f4 also `.cev`
  in RW2, `DTB:@RW2`, where gold keeps RW2 for the value); `if (ia[i] >
  0) ia[i]--;` gold steps the kept value, `SUBW; MOVW @RW1+_ia, A`
  (ag10_d p3); the stored-through-reloaded form `MOVN A, #1; MOVW A,
  @RW0+_tm; MOVW @AL, AH` (ag10_d p1, p4, p8); a plain statement pair
  with no if, `g = tm[i]; h = tm[i]` (gold no kept index, `MOVW A,
  #_tm; ADDW A, RW4` each, ag10_d p7).
- -O 3 line records (pa13). NOEMPTYJB (-O 3 up, loops made late): a
  for loop's trailing empty statements (`;`, a macro's `(c); {};`) entered
  at its body: their lines after the jump back, ahead of the closing and
  test markers there, not before the step as at -O 1 (NOEMPTYSTEP) (pa13
  ag13_b f1, f3; ext arp.c arp_init, udp.c udp_init, Slugebn.c chek_tem).
  NOW1NEST (-O 3 up): `while (1)` made a for set w1_for for every loop in
  its body too, so NOFORW1INS doubled an inner for's line after a call
  (`h(); for (i = 0; i < 18; i++) b(i);`); now only the while's own (pa13
  ag13_d f1, ag13_e f1; ext Main.c main of both alex262 trees).
  NOSINKCOMMA (-O 3 up): pre_loop_sinks' "the body's own statement sets
  it" missed a statement made a comma chain (a `?:` read into `.ct`
  first), so `s = 0` was sunk past the loop's setting (pa13 ag13_j f2,
  f3; ext NDD21.c Convert_n). NOKTPREO3: NOKTPRELN/NOKTSWLN (a known-true
  if's lines before it gone, a hollow switch's own and first arm's lines
  set aside for the block's end) at every optimised level, not -O 1 only;
  gold agrees at -O 3, -O 4, -K SIZE and -K SPEED (pa13 ag13_k; ext
  nsc_api.c NSCDataTransfer). Of the triage's 16 "line markers only"
  ext functions, 7 are now exact at -O 3 and udp_init label-only; the rest
  were allocator-only (appLED main, ResetCan, fifo_*, tcp_initseq,
  onCANTransmit_0/1 with label drift). Left: gold at -O 3 takes one more
  label in the late pass for each `while (1)` (pa13 ag13_g, ag13_h: 5
  per function where ours takes 4), and numbers a `while (1)` left by a
  break with code after it in the first pass where we do it late (ag13_i
  f2); gold drops the ._SYMBOL of a local when the function body starts
  with `while (1)` (ag13_d f1, f4); a constant global store before a for
  sunk past its setting in gold (ag13_d f5, `g = 2` not a local, so
  pre_loop_sinks passes it over); unrolled copies' empty-statement lines
  (ag13_a f1: gold "9, 10, 6" per copy after the jump back).
- -K SIZE / -O 4 against -O 1 (pa12). Widened -O 1 gates where gold
  agrees: NOCIFHI (-O 3 up and -K SIZE: an if comparing a ?:'s word with
  a constant, the ?: through a register temporary, not the frame; ext
  GLOBAL.C GetError x2); NOLRKHI (-O 3 up: a ranked-out long never
  shifted and live over no call in RL2; util.c putBIN_lword); NOLP2HI
  (-O 3 up: a long parameter's stand-in met by two narrower ones, the long
  none; arp.c arp_find); NOLRCHI (-K SIZE only, not -O 3 or -O 4: the
  running sum in a loop with calls kept in RL0; ip.c ip_checksum_buf,
  ip_checksum). NOSCLOOP (-O 4 and -K SIZE): a scaled index (`v * k`) is
  not reused inside a loop its first use is not in, it is made again
  there (gold: `NMTable[b][i]` in a loop after `NMTable[b][n]`); a loop's
  test and step count as outside it (NOSCLTEST); the finds left over are
  grouped again, a loop's own kept within it (NOSCLGRP); NOCSBXLP the same
  for cse_block's `if` after a run. NOSCLRETRY: a function the registers
  then do not do for (SDOmGR) is made again without NOSCLOOP's rule
  before the hold retry (SCLOOP_OFF). Gold probes pa12 ag12_ge, ag12_pb,
  ag12_cs, ag12_af, ag12_mr, ag12_mr4; ext nmtMaster.c
  masterReadNodeState/masterSendNMTnodeguard x2 now exact. Open: the sum
  order of a member array's element when not kept (gold joins a member's
  offset to the next subscript: `(cnt * 8 + 25) + i + &program`,
  `(b * 80 + n * 40) + (i + 7) + &t`, the right side first; ours folds
  it into the symbol or onto the last index: D1Ware.c GetDataWare,
  sdo.c resetSDOline, ag12_gd, ag12_ix); at -O 4 and -K SIZE `a[i++] =
  v` with i in a register is stored `MOV @RWi+_a, A` then `INCW RWi`, no
  `~pi` copy (cse_postidx; uart.c receive_line, ag12_rl, ag12_rl3), and
  `a[i] = 0` with i dead after is stored `@RWi+_a`, not by `MOVEA` into
  RWi (also -O 1, ag12_rl3 f3); https_loadbuffer two lines further off
  at -K SIZE (gold keeps the row's member from the test in the frame).
- -O 1 up: the address of a multi-dimensional or member array element
  summed as gold does (pa15, NOGADDR; parse.rs ga_index). Gold's rule
  (probes ag15_a-e, ag15_p-r, pa12 ag12_gd, ag12_ix): the subscripts
  before the first member are summed in order (T0), each `(x + k) * n`
  made `x * n + k * n` (`a[i+1][j]` is `(i*8 + 8) + j`, `a[i-1][j]` `(i*8
  - 8) + j`); a member's offset (nested members' summed, constant
  subscripts added to it) waits for the next subscript that is not
  constant and joins it (`s[i].m[j]` is `i*24 + (j + 1)`, `s[i].m[j+1]`
  `i*24 + (j + 2)`, `one.t[i][j]` `(i*4 + 12) + j`), and from there on
  the subscripts, later members too, are summed apart (M: `sa[k].a[i].m[j]`
  is `k*29 + ((i*4 + 1) + (j + 1))`); the address `base + (T0 + M)`, the
  left side made first. Constants fold, `(x + k1) + k2` and `k1 + (x +
  k2)`; a constant T0 meeting a member joins its offset (`s[2].t[i][j]`
  is `(i*4 + 60) + j`); a constant left at the top joins the symbol.
  Pointer bases the same (`p->m[j]` is `(j + 1) + p`), but in a loop body
  gold keeps the constant a displacement, `(p + x) + k`. Left as before:
  one subscript of a symbol, a member at offset 0 subscripted, a struct
  element outside a member. Passes that knew the old shape taught the new
  one: NOGALH (lh_kfold, `&sym + ((lh + K) + x)`, a pointer's too),
  NOGAROW (cse_rowidx), NOGASTEP (cse_stepinc, -O 3), NOGADISP
  (lh_fold_disp's two displacements, NDD21.c InitNDD21). A local array of
  structs (NOGALOC) only outside loops. Every reordering is a sum of the
  same terms mod 2^16. FCC907_TREE=1 prints each function's tree as
  codegen gets it. Ext: D1Ware.c GetDataWare now exact at -K SIZE, label
  only at -O 4 and -K SPEED; sdo.c, Uart.c, init.c functions closer.
  Open: `a[i][j] += 3` and `s[i].w[j] += 7` (gold `MOVEA RW1,
  @RW0+_a`, the index in RW0; ours holds `#_a` in a register through
  Q_ROWSUM, before as well); a pointer's word member in a loop (`p->w[j]`,
  gold `@RW+6`, a codegen rule moves 6 onto the index, ag15_r r3); a
  frame base made `ADDW RW4, A` then `MOVEA` (ag15_c d18); a CSE'd member
  sum kept apart from the symbol (ag15_e f6); `q = &sv[1]; q->m[j]`
  (ag15_p p3); resetSDOline/initCANopenMain's struct row kept from the
  member stores (gold `MOVW RW6, RW4`, then `(k + 7) + RW6`); gd f1, ix
  f2, the ag15_q/r loops allocator-only.
- -O 3 label numbering (pa14). NOAWTOP (-O 3 up, late): a loop with no
  test, break or continue whose body falls through (`while (1) h();`),
  in no if, switch or other loop and in a function with no return: one
  label more after its body, 5 a function where we took 4 (pa14 ag14_b,
  ag14_c, ag14_e 1; none in an if's arm, a switch, a do or another
  loop's body, ag14_d 1-4, ag14_e 4-6; none with a return anywhere,
  ag14_f 2-5). NOCSBRK (-O 3 up, late): a case that only breaks, with
  code after it in the switch and not in a jump table: no label of its
  own, its jumps to the switch's end, as a default that only breaks was
  (ag14_g, ag14_h 6, ag14_i, ag14_j; a jump table numbers it still,
  corpus iic_msg; with no code after it, only cases that leave, its
  label is the end's, corpus key2_event). NOCSDEAD: such a case (or
  default) after a jump keeps its own line only, the lines up to the
  next label gone, as at -O 1; none of its own if a line follows the
  jump already (`return -1; break;`) (ag14_i, ag14_j, ag14_l). NOCSBAB:
  its break after the jump past the cases takes no label; NORETBRK: nor
  a switch's break right after a return (ag14_m 0, 3). Ext
  tcp_client_demo.c and tcp_server_demo.c eventlistener and send now
  exact at -O 3, -O 4, -K SPEED. NODOSIDE (-O 3 up): a do loop whose
  test joins by && or || a second test with a side effect or a volatile
  read is made late (ag14_o 2, 5, ag14_p 4, 9, ag14_q); NODOENDTST: its
  end numbered after the test's own labels (ag14_q). NODOWINC (-O 1
  up): a word post-stepped in a later operand of a do's test takes its
  label too, a byte's still not (ag14_s at -O 1; corpus iic_init keeps
  the byte). Ext D1Ware.c OWWriteByte, OWReset, DS2482_search_triplet
  now exact at -O 3, -O 4, -K SPEED. NODOCOND (-O 3 up): a do loop with
  a `?:` in its body or test, or an && or || in its body, is made late
  too (ag14_v; ext util.c ctobits, putBIN and putBIN_int after it now
  exact). NOOWETAIL (-O 3 up): a tail call made a loop (NOTAILREC): its
  label more (NOTAILN) taken after the first pass, before the late one,
  so the later functions' first-pass labels are not moved (ag14_u; ext
  Timer.c getTime exact). NOAWLEFT (-O 3 up): a loop without a test
  (`while (1)`, `for (;;)`, `do .. while (1)`) left by exactly one break
  or return is not made late, only what its body holds, unless the
  function has a return outside such loops (`if (g) return;` before it:
  late) (ag14_c 0, 1, 9, ag14_f 6, ag14_w, ag14_x, ag14_z; two ways out:
  late, ag14_aa 4; pa13 ag13_i f2; ext uart.c receive_line);
  NOAWONUM: such a loop numbered as -O 1's, a label fewer, the first
  (ag14_aa against ag14_ab at -O 1). NODOW1END (-O 3 up, late): a do
  whose test is always true takes no end label unless a jump needs one,
  then numbered at the end (ag14_ac 0, 1, 4; ext uart.c getkey's own
  numbering now right). Left: `case 1: h(); case 2:
  break;` (fallen into) gold puts case 2's line after the next case's
  (ag14_k f8); a case or default that only returns (`default: return;`)
  takes no label in gold either, its jumps to the exit, but the exit's
  numbering after it did not follow (ag14_g 6, ag14_h 0-4); a `while`
  test of three or more joined by && (CANx_SendMessage, ag14_n: first
  pass and late counts both differ); a `while (1)` with a continue
  takes one label fewer in gold (ag14_c 4, ag14_e 7, 8, 10, 11), with
  `h(); continue;` two more (ag14_e 9); `while (1) h(); if (g) h();`
  numbered in the first pass by gold (ag14_e 0); such a loop first in
  the function: gold drops an unused local's ._SYMBOL and the loop's
  closing line (ag14_aa 0-3, pa13 ag13_i f2); `if (g) h2(1); while (1)
  { .. return; .. }` (ag14_z 0); `do { h(); if (g) return; if (g2) h();
  } while (g);` one label in another order (ag14_ac 2);
  `while (g) { h(); while (1) h(); }` gold one label fewer (ag14_e 2,
  3); `if (g) h(); while (1) h();` gold merges the if's label into the
  loop's top (ag14_d 5); if-else arms both `while (1)` (ag14_d 0).
- -O 1 up: the open items of the entry above (pa16). A compound
  assignment on a two-subscript element outside a loop is worked like one
  subscript, the summed index in RW0, `MOVEA RW1, @RW0+_a` (NORSUMSYM;
  the old Q_ROWSUM hold of `#_a` stays for -O 0 and loops, probes ag16_a
  f1-f20, ag15_a s3, ag15_b c2). Seen beside it, true of one subscript
  too: `x -= y` with y simple reads y after the element, `SUBW A`, a word
  under a cast as the operand (NOIXSUBS, NOIXSUBM; ag16_c h1-h5, ag16_d);
  a byte's postfix `x++` at a summed index as `+= 1` (NOIXBINCX; h10,
  h12, h13); the index sum's left kept in the index register, `ADDW RW0,
  A`, not a leaf's RW4 (NOIXT4; ag16_e e1). A frame element's sum kept in
  RW4 the same, `ADDW RW4, A` before `MOVEA A, @RW3+d` (NOT4HELD; ag16_f
  d1, d3, d5, ag15_c d18). In a loop's body index_plus leaves a
  pointer's constant a displacement, `(p + x*k) + c`, `@RW5+6` (NOPXLOOP;
  ag16_s, ag16_r, ag15_r r3). A local pointer set once to a static's
  address and read in no loop is put in as a variable index's base too
  (NOLCIXBASE; ag16_t, ag16_q; t4, in a loop, keeps it in RW2); one set
  to the address plus constants (`&sv[1]`) only when read once, there as
  that base (NOLCSYMK; ag16_u, ag16_p; not u1 `*q`, u8, v1-v6, two
  reads); a constant on the index then joins the symbol's, `#_sv+13`.
  A pointer in memory (frame or static) at a summed index, `p[i+j] +=
  2`, `p->m[j] += 2` (gold: the index into RW0, the pointer read and
  added each time, `MOVW A, @RW3+6; ADDW A, RW0`; ag16_w, ag16_d k1, k9,
  ag16_x, ag15_p p13) was tried as NOIXPMEM and taken out again: it gave
  wrong code (gate sets mg m57 -K SIZE, mgd m370 and m399 at -O 1 up,
  MEDIUM; in m399 the loaded value was put in RW4, the register holding
  the index, and the next `ADDW A, RW4` used it as the index). No ext
  function had changed with it. Left as a lead, with: d6 (gold drops a
  dead local array store), ag16_c h6/h15 (a loop-invariant element
  address hoisted), ag16_w w1/w7, ag16_r/s loops allocator-only, byte
  `a + b` returned as `ADD A, mem` (v3, v5).
- Indexed stores with the index in a register (pa18). NOPSIX (-O 1 up):
  a parameter's register stand-in (PSTAND, a `.cse` by name) is not a
  kept common index: a constant stored at it is not addressed first
  (ix_cse), and at -O 1 the dead-index passes (dead_index_movea,
  dead_index_any) leave `MOV @RWn+sym, A` as for a named local, where we
  made `MOVEA RWn, @RWn+sym` (ag18_a f1, f4, f6, f7, f10, ag18_c c1, c2,
  c4, c6, c7, ag18_t t2-t4; pa12 ag12_rl3 f3). NODXNMHI: the same at -O 3
  up, and dead_index_movea's named-local exemption widened from -O 1
  (ag18_d d1, d2; a named local is still taken by dead_index_any: corpus
  tuner.c tuner_pty_preset_store at -O 3). NOSTEPAFT (-O 4, -K SIZE, -K
  SPEED): `a[i++] = v` and `x = a[i++]`, i a word local or parameter
  (not a byte, not global, address not taken), byte or scaled index, the
  step not in a call's argument: no `~pi` copy, the statement through i
  as it is, the step after it (`MOV @RW0+_b, A; INCW RW0`; ag18_p p1, p2,
  p7, p8, p11, p13, ag18_q q6, q7, q9, q10; pa12 ag12_rl, ag12_rl3; ext
  uart.c receive_line 28 to 22 lines off, variahw.c hex_convert). -O 3
  still copies (gold too). Left: a byte i still copied at -O 4 (gold
  too, ag18_p p12); the step in a call's argument (gold: after the
  argument, before the call, ag18_r r1) and in an if's test (gold: after
  the load, before the branch, ag18_q q4); a parameter index given RW4
  where gold has RW0 (allocator: ag18_p p3, p4, ag18_q q2, q3, q8); at
  -O 4 a `do .. while (1)` left by break keeps its closing line after
  the jump back (receive_line, ag12_rl f2: `._LINE 0, 24` after BRA);
  `b[i + j]` twice not kept as a common value (ag18_c c3); `b[i + 1]`
  after `b[i]` (i a named local) through MOVEA where gold stores `@RW0+
  _b+1` (ag18_d d3); a frame array's dead `~pi` copy register not reused
  for the address (ag18_a f9); unrolled loops with a call (ag18_p p10,
  ag18_q q1).
- -O 3 label numbering, continued (pa17). NOAND3N (-O 3 up): a while
  whose test is a plain chain of three or more tests, all && or all ||,
  takes its first-pass labels as the late pass will (the owed count
  measured, taken at the next function or before the late pass);
  NOCHPRE: late, the guard's and the bottom copy's node labels numbered
  ahead of the loop's own; NOSPAREROT: a byte or memory second
  operand's spare label numbered after the node labels (rotation);
  NOINC2DUP: a word or long post-step in the second test takes one
  label more in each copy (ag17_n, ag17_p-ag17_y; ext global.c
  CAN0/1/2_SendMessage_R exact at -O 3, -O 4, -K SPEED). NOSTEP3RD
  (-O 1 up): a post-step past a chain's second test takes no label.
  NOCSRETX (-O 3 up, late): a case or default that only returns takes
  no number of its own after a jump; when labels after it are in use,
  the exit is numbered after them (ag17_h 0-4, 7; with none, ext
  bootp.c bootpc_run, the exit kept where it was). NOIFMAPCS: an if's
  renumbering renames the cases' labels too (ag17_i 6). NOCSFALLN (-O 1
  up): a case that only breaks, fallen into from code (not from a jump
  table), puts its line just before the next case's label, after that
  case's own line (ag17_k, ag17_l at -O 1, -O 3, -O 4, -K SIZE, ag17_m;
  a jump table before it: ext tcp.c tcp_poll keeps its place).
  NOAWLMRG (-O 3 up): a `while (1)` or `for (;;)` right after an if's
  end label, only its own lines between, takes that label into its top
  and the lines go (ag17_o, ag17_p 0, 2, 3, 5, ag17_q2 4; all on one
  line it is left, ag17_o 2). Ext ObrCmd_R in global.c is 24 lines
  worse at -O 3, -O 4, -K SPEED: a code-diff function whose earlier
  +1 (parse_cmd's for loop, hoisted, two tests) an old -6 offset used
  to hide. Left: a constant store just before `while (1)` goes after
  the loop's lines in gold, the lines at a block start then one
  (ag17_p 1, ag17_q2 1, 2); `while (1)` with a continue (gold one label
  fewer, `h(); continue;` two more; its line records differ too);
  mixed chains `g && (g2 || g3)`, `(g && g2) || g3`; `while (g && g2
  && g3) { if (g4) break; h(); }` (ag17_y 5); the one-line forms of
  ag17_o.
- Wrong code, -O 3 up (NOUCSPAN): an unrolled loop's counter (`.uc`)
  was given the same register as a `~pi` copy in the loop body. The tree
  still holds the original test, so liveness saw the counter read only by
  its own step and dead after its setting; nothing interfered with it.
  The counter now interferes with every variable set or live from its
  setting to its last step. Found by csh13 t1, `for (k = 0; k < n; k++) {
  b[i++] = v + k; wv[i++] = k * 300; }` at -O 3 (RW6 both the counter
  and `i`'s copy). Gold uses RW4 for the copy and RW6 for the counter.
- Byte elements at a register index plus a constant, kept index sums
  (pa20). NOKSYMOUT (-O 1 up): `b[i + k]`, i a local or parameter in a
  register, k > 0, outside a loop: the constant folded into the symbol,
  `MOV @RW0+_b+1, A`, where we made `MOVEA RW1, @RW0+_b` and `@RW1+1`; in
  a loop gold keeps the MOVEA (ag20_a a1, a3, a7-a10, ag20_c c3, c9;
  loops c1, c5, c7, c10; pa18 ag18_d d3). NOIXNEGK: `b[i - k]` with i a
  named local's register: no MOVEA, `MOVW A, RW0; MOVN A, #k; SUBW A;
  ADDW A, #_b` (a word's in a loop or not, a byte's outside loops; a
  byte's in a loop keeps `@RW1+-1`: ag20_f h1, h2, h4, ag20_j n1-n5,
  corpus lcd.c lcd_send_text). NOCSEIJ (cse_bsum): the sum of two locals
  or parameters never written, a byte element's index at least once,
  reached twice or more (either order, also as a plain value): kept in a
  `.cse` set at its first use (ag20_g g1, g5, g7, g9-g12, pa18 ag18_c
  c3). NOBSUMST: a store at that kept sum outside loops, the address made
  first whatever the value short of a call (`MOVEA RW1, @RW0+_b; MOV A,
  _g; MOV @RW1, A`, ag20_i m1-m4). No ext function changed at any level.
  Left: a call's value stored there (gold keeps the value in RW1, the
  address in RW4, m5); loads at the kept sum (gold gives it RW4 and adds
  the symbol, g2: allocator); `b[i + 1]` twice and a sum of two written
  locals (gold keeps i + 1 / folds it into j's register, a12, g3, g4); a
  local set from a call and read once at `b[i + k]`, `w[i]`, `b[i + j]`
  (gold carries it in A, the address made there: ag20_e f3, f4, f6, f7,
  ag20_a a2, ag20_c c3, c4); `(&b[1])[i]` still MOVEA (ag20_b b1); `g =
  i` right after `i = x()` reloads A from the register in gold (ag20_b,
  ag20_d e2). Item 3 (a frame array's address made in place in a dying
  index register, pa18 ag18_a f9, ag20_h, ag20_k): gold picks the
  address temporary's register as its allocator would (in place in the
  dying index in k4, p6, the ~pi copy in f9/k1, but RW4 in p4 with
  another register local live, a new pushed RW1 in p1): left to the
  allocator.
- Single-subscript compound operations (pa19 ag19_a-ag19_m; pa8 d20, d24,
  f19). Wrong code fixed: `ba[um] op= f()` at -O 1 up (byte_call_store's
  late form) read the element at the index before the call and stored it
  at the index read again after it; a wanted value (`un = (ba[um] |=
  f())`, `uw = (wa[um] -= gw())`) was read once more after the store, at
  every level; a frame array at a byte index after a call did not
  assemble (`ADDW A, #@RW3+-4`, NOBCFRB). Gold keeps the index: NOIXCKEEP
  (-O 1 to -O 3, -K SIZE; NOKEEPO0 the same at -O 0), `sym[i] op= r` with
  r calling, a byte or word element (members too): the index into RW0,
  the element read into RW1 (a byte at displacement 0 at the address
  summed again from the variable), r made, `MOVEA RW0, @RW0+sym` after
  it; a call alone the right side: kept in RW4, `MOVW A, RW1; op A, RW4`
  (shifts `LSLW A, R0`, unsigned `*` MULUW); a wanted value: r then `op
  A, RW1` (a word's `op RW1, A`), a byte's ZEXT/EXT, kept in RW1 over the
  store. A byte at displacement 0 whose index a call cannot change (a
  parameter or local, address not taken) keeps byte_call_store's late
  form (NOBCKEEPIX marks the rest; NOBCKSZ: so at -K SIZE too; NOIXCLATE:
  its wanted value, ag19_c c10). NOIXDIVT: a byte `sym[i] /= r`, `%=`
  (i, r plain): the element read at the summed address, DIVW/MODW, the
  quotient in RW0, the address summed again into RW1; an unsigned word
  divisor `MOVW RW1, r; ZEXTW; DIVUW` with the address kept in RW0 first.
  NOUPOW2 (every level): an unsigned word `x %= 2^n` as `x &= 2^n - 1`,
  `x /= 2^n` as `x >>= n` (was DIVUW). NOCEVSTEP: NOELVAL's region, the
  element itself stepped (`if (ia[i] > 0) ia[i]--;`, `op= r`) as `x =
  .cev op r` (ag10_d p3, ag19_l; left: the allocator's order of .cev
  against the index). NOIFIXMEM: a near pointer element at a `.cse`
  scaled index set in an if's test is a memory operand `@RWn+sym`, so a
  store through it is the value, then `MOVW A, @RW0+_tm; MOVW @AL, AH`
  (ag10_d p1, p4, p8, ag19_l l16-l20, ag19_m m5-m12). Gold bug (for
  docs/ORIGINAL-BUGS.md): at -K SIZE only, `ba[uw] op= f()` with uw a
  global word reads uw again after the call (ag19_a a6, ag19_b bbw*,
  ag19_c c5, c9); ours keeps the index (as gold at -O 1). Left: pointer
  bases `pb[um] op= f()`, `p[um]` (ag19_a a19, a20, a25) and long
  elements (a15) (ours right, another form); a register index (ag19_b
  bbl*); byte shifts at a parameter index (ag19_h h1, h2); a call inside
  a larger right side (h12, h16, h17); plain stores `ba[um] = f()` at -O 1
  (gold the index first, ag19_d); `wa[um] /= vw` wanted (ag19_j j18),
  long `/=` (j19); a frame or pointer base `/=` (ag19_k k3, k4); `%=
  256` (k6); the statement-level `.cse` pointer register reuse (ag19_m
  m1-m4, ag19_l l21).
- Wrong code, -O 1 up (NOARGRT): a call's argument kept in a register
  before the pushes (another argument calling) was left in another
  register than the one planned when its evaluation lowered rt (a near
  element's address in RW2), and the planned one was pushed. Seen in
  miscgen ms70 m19056 f2 and m18974 (SMALL and MEDIUM): `isum(4, u.w &
  0x3FFF, gi[k % 6], (tab[k & 3].f.a & 0x1FFF) + (gi[k % 6] & 0x1FFF),
  isum(1, gi[t % 6]))`, the sum built in RW2, RW4 (then RW7, by NOHELD7)
  pushed: `k & 3`. The value is now copied to the planned register. It
  was already in master before this round (it shows only after the first
  attempt runs out of registers and the function is made again).
- NOAWLMBRA (-O 3 up): NOAWLMRG's merge of an if's end label into a
  following `while (1)` / `for (;;)` top not made when the code before
  the label ends in a jump (the if's arm returns): gold keeps the label
  and its lines (mod kernel.c msg_idle, lost at -O 3, -O 4 and -K SPEED
  with NOAWLMRG). pa17's probes are the same either way.
- A call's value carried in A into an element's index, a narrowed
  register store's reload, `b[i + k]` kept (pa22). NOFWDGIX (-O 1 up,
  first_leaf): a file-level array's or a near pointer's element at a
  computed index (`b[i + k]`, `b[i - k]`, `b[i + j]`, `b[i + gw]`, `w[i]`,
  `w[i + k]`, `L[i]`, `p[i + 1]`, not a plain `b[i]`): the index first, so
  a local set from a call and read once there stays in A (`CALLP _x; ADDW
  A, #_b+1; MOV A, @A`); stores too when the value has no call
  (NOFWDGIXST). NOFWDGIXOP: such an element as a file-level word's
  compound operand (`gw -= w[i]`), with a file-level word or constant
  (`gw = gw + w[i]`, `w[i] - gw`, `w[i] * 3`, `if (w[i] < gw)`), negated
  or complemented (ag20_e f3, f4, f6, f7, ag20_a a2, ag20_c c3, c4, ag22_b,
  ag22_c). NORLNARB: `g = i`, g a file-level byte, i a word register
  variable: the reload `MOVW A, RWn` after `MOVW RWn, A` kept (ag20_d e2,
  ag20_b b4, b5, ag22_d, ag22_e; not a member's or an element's store, e2,
  e3). NOCSEIK (cse_bk): a never-written local or parameter plus or minus a
  constant, a byte element's index at least once, reached twice or more,
  all in the function's own straight-line statements: kept as `.cse`, the
  elements `*(&b + .cse)` (ag22_f k1, k3, k6-k8, k10, k11, k15, ag20_g g3;
  not two constants k4, written k9, in an arm k12, a loop k16). Wrong code
  found on the way and fixed: in LARGE/COMPACT the kept word was added to a
  far array's address as a long without extension; far arrays are left
  out. No ext function changed at any level. Left: a12 (i set from a call,
  read twice: gold keeps i + 1 and carries i in A); byte compound
  `g += b[i + 1]` (gold loads g into RW1 first); `w[i + 1]` twice (gold
  keeps `i * 2 + 2`, k5); two loads (k2, RW4); `(&b[1])[i]`, `*(b + 1 + i)`
  (b1-b3, b6); `g2 = i` after `g = i` (gold ZEXT, d7); a frame array's
  `a[i + 1]` (ag22_b f15); one-line pairs at -O 3 (line heuristics).
- -O 3 label numbering, continued (pa21). NOGUCNEST (-O 3 up): in a
  rotated loop's guard copy whose test is joined by && or ||, a
  constant compared with a widened byte keeps its widening (the
  compare made as words), as gold does; one label fewer (ag21_b, ag21_c
  3-8, 10; ext global.c and Terminal.c parse_cmd, ServiceBootloadUpd,
  conv_hex_R, wait_mks_R, StrHexToLong_R, write_MHX_com_R much closer).
  `while (1)` or `for (;;)` late: NOAWLCNT, a loop left by one break
  but with a continue is made late as before; NOAWCLAB, a loop with a
  break or a continue of its own (a break-only one not inside another
  loop, NOAWCLNEST, ag21_q) numbers its breaks' end after the body, a
  continue's label just before it, with no other labels after the body
  nor a break's label mid-if (ag21_f 0-11, ag21_h 0-7, ag21_m 0-5);
  NOAWCLINE, its line records: the loop's line before the jump back and
  the continue's own after it, a bare `if (c) continue;` arm marked so
  its line goes with the jump when the test is turned to jump back
  (kept after a bit test, corpus main.c), the pre-top line kept when
  code comes before the loop (ag21_o). NOAWLMALIAS fixes a wrong
  branch: a label merged into a `while (1)` top by NOAWLMRG was still
  the target of an enclosing for loop's jump back, made later, and
  was never placed (ag21_q: `for (..) { while (1) { h(); if (g)
  break; } }`); such jumps now go to the top. Ext ObrCmd in
  bootloader.c is 5 lines worse at -O 3 (3 at -O 4, -K SPEED) and
  ObrCmd_R in global.c 3: code-diff functions whose label offset
  moved, bootloader.c having an independent -16 first-pass deficit in
  its late functions fwait, erase and write. Left: write_MHX_com_R +1;
  ObrCmd_R's CMD_READ case (`while (1)` in a for, its line 1368
  repeated); gold dropping an `if (g) continue;` whose two outcomes
  meet (ag21_f 6, ag21_d 2); dead code kept after a `while (1)` with a
  continue (ag21_e 2); a continue inside a switch (ag21_i 7); `while
  (g)` with break or continue arms in an if/else (ag21_i 0-3, ag21_j
  2, 3, 6); the missing `._LINE` of a while's closing brace after a
  nested break (ag21_q); the mixed chains (item 3), not started.
- Wrong code, every level and model (NORMWSTV): a compound assignment's
  wanted value (`x = (ba[um] |= gf())`, `x = (wa[um] -= gf())`) whose
  right side calls (or has side effects) and whose target's address is
  made from memory was the target read again after the store, the
  address summed again from the index the call had changed. Seen where
  NOIXCKEEP does not take it: -O 4 and -K SPEED, -O 0 far data, and an
  index reached through the `.g` address register (pa23 csh14 t1, um
  read around the statement). Now the value is the one stored: still in
  A after `MOV @RWn, A` (a byte ZEXT/EXT), or read back through the same
  operand after a step in memory (`SUBW @RW0+10, A`; s.w[gi] at -O 0).
  NOGIXKEEP (-O 1 up, where NOIXCKEEP runs): an index `*.g` (a global
  through its address register) taken by ix_call_keep as a global's, so
  gold's shape (index kept, `ADDW A, @RW1` for the element, the address
  summed from the kept index after the call); left: register choices
  (gold's RW2/RW5 for our RW6/RW7, as for a plain global index). Gold
  bug (docs/ORIGINAL-BUGS.md ### 15): at -O 4 and -K SPEED too, `x =
  (ba[um] |= gf())` reads um again after the call for the store (pa23
  ag23_a). Runtime probes pa23 rt/ag23_r*.c (every integer type, seven
  operators, global, static, frame, `.g`-placed and pointer bases,
  members): 408/408 right in four models at six levels.
- Byte operations with an element, `g = i; g2 = i;`, frame and
  `(&b[1])[i]` elements (pa25). NOBPREL (-O 1 up): two bytes under + -
  & | ^, a plain byte variable in memory on the left (file-level,
  static, frame, `b[3]`), on the right a byte element whose address is
  made (a computed or frame index, `*p`, `p->n` through a pointer in
  memory, MOVEA in a loop): the left read first into a register, then
  the element, `OPW A, RWn` (NEGW after SUBW), for `g op= e`, `g = g op
  e` and `x = g op e` alike; a leaf with a variable in RW4 set in the
  block uses RW5 (ag25_a, ag25_c, ag25_e, ag25_g; not an element on the
  left, a product or a shift, a6, a17, a19). NOBRIXS: an element read as
  `@RWn+_b(+k)` (a register index, `+ k` outside a loop) is a memory
  operand there: `MOV A, @RW0+_b; ADD _g, A`, else left then right,
  `OPW A` (ag25_d, ag25_e). NOFWDIXB: a local set from a call and read
  once by the next statement but not first is no register variable to
  gold there: its element is made (ag25_a a3, a12, ag25_d d8). NOZXNARB:
  `g = i; g2 = i;` (file-level unsigned bytes, i a local word): the
  second ZEXT from A, a third read from g, a word `w = (unsigned char)i`
  so too (ag25_z, ag22_d d7; not a signed byte, an element, a member, a
  file-level word). NOFWDFIX: a frame array's element at a computed
  index carries a call's value in A as a file-level one's (NOFWDGIX);
  NOFRIXPL, NOFRKOUT: outside a loop a frame array's constant is added
  to the (scaled) index, not folded into the MOVEA or a displacement
  (ag25_h, ag25_q, ag22_b f15; in a loop folded, q3). NOIXDOUT:
  `*((&b + i) + k)` outside a loop and not storing a call's value as
  `@RW0+_b+k`; NOCSTIXK: `(T *)(&b + k) + i` the same (ag20_b b1-b3,
  b6). Runtime test ag25_rt in all four models at -O 0, -O 1, -O 3, -K
  SIZE. No ext function changed at any level. Left: `w[i + 1]` twice
  (gold keeps `i * 2 + 2` in RW0, ag22_f k5) and the two loads of k2
  (the common value in RW4 to gold): register choices; a12 (i from a
  call read twice: gold keeps i + 1 and carries i in A, cse_bk runs
  after the forwarding decision); z11 (the second read CSE'd away, i
  then carried in A); h2 (a dead index register reused in place); a
  frame element read twice (gold keeps `i + 1`); `g += b[x()]` (g kept
  over the call in RW0, c18); `ps[i].n` (c24).
- -O 3 label numbering, continued (pa24). NOMIXCH (-O 3 up, not -K
  SIZE): a rotated while's mixed test (`g && (g2 || g3)`, `(g && g2) ||
  g3`) takes, in the first pass, two labels per operator whose first
  operand is a chain and one fewer otherwise (the saving taken before
  the next function's case labels, else a label was named twice, mgd
  m336); late, those operators' labels are numbered before the guard,
  nested chains none more, and the line marked again before a right
  operand after a chain (ag24_h-k, ag24_ay, pa17 ag17_r 12, 13, ag17_s
  12, 13, ag17_y 5). NOWDBLAB: late, an if/else in a while or for body
  whose then arm breaks (THBRKNE) or whose else is a bare break
  (ELBRKNOL) takes a label more, after the first loop's top when the
  else arm holds a loop (NOWDBLOOP) (ag24_b-g, ag24_y, ag24_z, pa21
  ag21_i 2, 3, 8, ag21_j 2, 3, 6). In a do body gold numbers the
  break's label again at the body's end instead (ag24_q, ag24_u, ag24_e
  2, 3): written but left off unless NOWDBDO is set, ext D1Ware.c
  OWSearch (a label over at its do's start, its code not gold's)
  coming out worse. NOWFBEXIT: a guarded while with a break, its exit
  renamed to the label numbered after the bottom test. NOORLPSP: the
  NOLOREX label of an `||` if with a loop in its then arm only when
  the `||`'s second takes a spare (ag24_aa-ac, corpus code.c). NOANDXLM:
  NOANDXL's no-label rule not when the second test reads memory the
  first does not (ag24_ag, ag24_ah, ag24_ai; corpus misc.c keeps it for
  `*p >= a && *p <= b`). NOCONTSW: a continue inside a switch counts as
  the loop's (ag21_i 7 made late); NOCSCONT: late, a case whose arm is
  a bare continue takes the continue's label, none of its own. Ext:
  CAN.asm onCANTransmit/Receive, sdo.c sendSDO, SDOmGR, proceedSDO at
  -O 4 and -K SPEED, timers.c decrement_timers better; sdo.c SDOmGR and
  proceedSDO at -O 3 worse (846 and 2264 diff lines from 830 and 2216):
  the file's first pass is four labels short in SDOmGR (its code not
  gold's at -O 3, the same with or without these rules) and the late
  offset, made uniform by the sendSDO fix, no longer happens to line
  up. Left: gold does not fold `if (a && b) break;` (nor `||`) into
  the chain's last branch when the break has a line of its own (`BEQ
  else; BRA brk`), even at -O 1 (ag24_ar, ag24_as); a for's mixed test
  (ag24_k 7); a do's mixed test made late (ag24_k 9); a do's
  `if (g) break;` without else, its exit numbered last (ag24_b 8,
  ag24_q 4); gold dropping a last `if (c) continue;` (ag21_f 6, ag21_d
  2: its labels still numbered, one at -O 0 and -O 1, two at -O 3,
  and not dropped at -O 0 when the arm is a block); dead code after a
  `while (1)` with a continue (ag21_e 2); write_MHX_com_R,
  ObrCmd_R and bootloader.c unchanged, not reached.
- Register choices left as "allocator" (pa26). NOCEVBYTE (-O 1 up): the
  one named register local a byte used in a loop, beside it only an
  element's kept pointer value (`.cev`, the NOELVAL temporary, read
  through) and a kept test value: the `.cev` first (RW0), the byte RW1,
  whatever their weights (ag26_e e4-e6, ag26_f f3, f4, f6, f8, ag26_h,
  ag26_i, ag26_j; not with a second named register local, h1, i6, j4,
  m2, nor a word counter, f5, g3; ext Timer.c TimerService at every
  level). NOCTWCEV (-O 1 up): NOCTWLOW's test value first not when the
  pointer beside it is a `.cev`: then it comes last (`if (pt[i]) if
  (*pt[i] > 0) (*pt[i])--;`, ag26_k k5, ag26_a a1-a3, ag26_e e1-e3,
  byte or word counter). NOP54CNT (-O 1 up): finalize_regs's pair moved
  off RW4/RW5 (a shift's R0) in RW4's order, not RW5's first for its
  covering run, when RW5 holds two locals or more one after another
  (`as2 = ch`) and RW4 one heavier than each (ag26_q q1, ag26_r r5, ext
  system.c hextoascii; RW5's one local covering stays first: corpus
  tuner_am_as_add, lcd_put_xcd_time; r1 left). Ext before/after, exact
  functions: O1 611/780 -> 614, O3 528 -> 531, -K SIZE 582 -> 585, O4
  508/764 -> 511, -K SPEED 508 -> 511, O0 846/846; nothing worse.
  Register-only ext diffs (registers masked equal) after: O1 11 (InitNDD,
  NE2000WriteEthernetHeader, tcp_poll, the rest ._FPARAM lines of the
  next function's parameter), O3 18, -K SIZE 23, O4 24, -K SPEED 24.
  Probed and left: the byte counter against any word temporary or named
  pointer follows no weight gold shows (j2: a byte counter read eight
  times still after a `.cev` of weight 20; l1: a word counter before a
  named pointer, k4 a byte one after it); nested byte counters (ag26_o
  o1, o2 against o3, o4: one more store of i turns the order; InitNDD);
  NE2000WriteEthernetHeader (a signed byte counter after a frame
  pointer stand-in once that is read twice more, t1 against t6, not a
  word counter, t2). `x = (L op= r); use(x)` (pa23 t1, ag26_b, ag26_c,
  ag26_d): gold gives x no home (`A, 0`) wherever its uses lie in the
  statements straight after it, even across calls and a later `x = 5`
  (b7, c1, c11, d4-d10), the compound's own value register serving as
  x (RW1 beside the index's RW0); x a register local only when read in
  a loop or an if's arm (c2, c14): not started (the codegen's value
  temporary would have to be x's register). Wrong code found by the
  runtime test, COMPACT and LARGE (far data): NOCTWIDE (every level) a
  ?:'s value kept in a frame temporary, long or far pointer, an arm a
  word (`st.t[k] = c ? 0 : &v[k]`, the null pointer's 0): the arm now
  widened (ZEXTW, EXTW for a signed integer) before the MOVL, which
  stored what MOVN had pushed into AH as the high word; NOLRBCOND (-O 1
  up) lrow_base's kept widened local (`.lc`) not made when the local is
  reached in a ?:'s arm or the right of && / ||: it was set in one arm
  and read unset after the join on the other path (`p = k == 3 ? 0 :
  &tv[k]; st.t[k] = p;`). Both were in master already. No corpus
  (MEDIUM, small, compact, large), r955, r967, mod or ext function
  changed by them. Runtime tests pa26 rt/ag26_rt.c and rt/ag26_ct.c in
  four models at six levels. Left: at -O 0 gold widens such an arm by
  ZEXTW where a direct store gives ours EXTW (`gp = k ? 0 : &v[k]`,
  rt/d3.c n1; the same value), and gold stores the ?: arms straight to
  the element with no frame temporary (rt/d2.c m2).

## -O 3 hoists and unrolled locals (2026-12-31, agent 28)

Probes pa28 ag28_a-g. Of the ext functions exact at -O 1 but not at
-O 3 (58), most are register choice or ._FPARAM lines (26), unrolling
(10), loop guards and inits (9), hoists (5), label or string numbering
(2) and others (6). Fixed:
- NOMBRKO3: a global struct's member read only in the test of an if
  leaving the loop by a return is hoisted at -O 3 as at -O 1 (NOLHBRKM
  was -O 1 only); a plain global still is not, and -O 4, -K SIZE and
  -K SPEED hoist neither (ag28_a f1, f3, f4; ext GLOBAL.C GetError).
- NOLMEMO3: a frame struct's member as a loop bound, hoisted at -O 3
  too (NOLHLMEM was -O 1 only; not -O 4 nor -K) (ag28_b g1, g2; ext
  pdo.c PDOmGR).
- NOUNRINA: a local set once and read once in a loop the late pass
  unrolls by eight is no longer folded into its read nor carried in A:
  gold keeps it in a register, each copy setting it (ag28_c h1, ext
  Uart.c puts at -O 3, -O 4, -K SPEED). Its register is the
  allocator's: right when the bound is a local (h1), RW6 for gold's
  RW1 when the bound is a parameter (h2, e1, e4, e5 already wrong
  before). Run time SAME in all four models at every level (rt/ag28_rt.c).
Open: at -O 3 (not -O 4) a loop storing a call's byte through a
parameter pointer (`data[i] = f()`) is not unrolled: the first copy
keeps the pointer and index in scratch registers over the call, no
register is free, TEMP_CLASH makes it again rolled (ag28_g s1, s2;
ext i2c_Func.c Low/HighDensSequentialRead); gold unrolls a step-3 loop
too, its count by DIVW (ag28_d k3); unsigned-`i < n - 1` loops (ag28_f).
- Common values against carrying a value in A (pa27). NOKWCSE (-O 1
  up): cse_bk's `i + k` for a local or parameter that is written, now
  before the forwarding decision (in `locals`), between two writes of
  it, the uses in the function's own straight-line statements, none of
  them writing it: `i = x(); b[i + 1] = g; b[i + 1] = 0;` keeps `i + 1`
  set from A, i carried there (pa22 ag20_a a12, ag27_a a1-a3, a7, a8,
  a10-a13, a16, a17, a19-a21, ag27_b b1-b7, b9-b11, b15; not two
  constants a6, a use in an arm a9, i = gw propagated a4). NOKWCMPD: a
  statement `b[i + 1] op= y` or `b[i + 1]++` is two uses, made `x = x op
  y` (ag27_d d2, ag27_e e5, e6, e12). NOKWMULTI: two reads in one
  statement, no store there, are the element's value, not the index's
  (ag27_b b13). NOKWGFWD (early and late): the first use a file-level
  word's store `gw = i + 1`, the rest before any call, store through a
  pointer or to gw: the rest read gw, no common value (ag27_h h1, h3,
  h9, h10, ag22_f k14; not past a call h2, `*pw = 0` h4). NOBKFLAT: any
  sum of a byte array's address, the variable and constants is the
  same key, `*(b + i + 3)`, `(&b[3])[i]`, `*(b + 3 + i)` (ag27_j,
  ag25_p p6). NOBKRMW: `b[.cse] = b[.cse] +- 1` not INC/DEC in place,
  read and stored through the made address (ag27_d d1, d6, ag27_e e7);
  NOBKLFIRST: `b[.cse] op g` the element first, as written (d3, d4,
  e10, e11, ag27_f f4); NOBKRLNAR: `g2 = i + 1` (a byte's store of the
  common value as it is set) reloads from the register (ag27_i, ag27_h
  h5). NOZXFOLD: `g = i; g2 = i;` the second (and more) set from g
  before the forwarding decision, so a call's value is carried in A,
  ZEXT from A as before (ag25_z z11). NOBPRCALL: `g op= b[x()]`, `b[x()
  + k]`: g read first, kept in RW0 over the call (ag25_c c18, ag27_k
  k1, k2, k4, k5, k12). NOBPRMEM: a member of an element at a computed
  index, `ps[i].n`, `sa[i].n`, is an element whose address is made
  (k8, k9). NOMIXOFF (-O 1 up, near data): reading a member past the
  start of an element at a computed index through a pointer variable
  (in memory, the frame or a register): the member's offset added to
  the index, then the pointer, read through A (`LSLW A; MOVN A, #1;
  ADDW A; ADDW A, _ps; MOV A, @A`), the index first for the forwarding
  (ag27_m m1-m3, m5, m7, m8, m10, ag27_l l1, l2, ag25_c c24; -O 0 keeps
  `@RWn+d`). Runtime test pa27 rt/ag27_rt.c 24/24 right (four models,
  six levels). No ext function changed at any level. Left: register
  choices with i kept in a register beside the common value (gold i RW0,
  the common value RW1; ours swapped: a2, a3, b1, b3, b6, b10, c3, i3,
  j4, p6), two such values (b8); uses in an if arm (b16, b17), `i + j`
  for a written i (a18), word elements `w[i + 1]` (a22); a dead store to
  a global dropped by gold (h7, a24, h6); `ps[i].n` stores and
  read-modify-writes (m6, m12, l3) and `b[i] &= g` in place (f3);
  `g = b[i + 1]++` (e13); O3/-K SIZE one-line functions' last-use MOVEA
  register (line heuristic, as before).

- Crash, -O 1 up, SMALL and MEDIUM (predates the round): the temporaries'
  relocation in opt.rs looked up the extent of a temporary that is on no
  line of the body (RW0 left in the list), and panicked. It is now skipped,
  as there is nothing to move. Output of every file that compiled before is
  unchanged. Found by callgen c18320 (ca68 batch).
## -O 1 values of locals met again (2026-12-31, agent 31)

Probes pa31 ag31_a-i. Of the 162 ext functions with code differences at
-O 1, the first differing hunk (registers masked) is: which locals and
parameters get registers, entry copies, frame layout 74; register
choice only (mostly the next function's ._FPARAM lines, three a DTB:
prefix from another register) 26; kept global addresses (`.g`) 20;
common values 10; compare, branch and loop forms 8; address making and
indexing 8; a value carried in A or read back 7; widening forms 3; line
records 2; call argument order 2; operand order 2.
- NOARCSE (-O 1, -O 3, -K SIZE; avail.rs cse_arith): gold keeps a value
  worked out from locals and parameters alone (none address-taken or
  volatile; a far pointer cast to an integer too) and constants by + - *
  & | ^ << >> ~ and casts, met again in a later statement, an if's arm
  or a later call's argument, its variables unwritten between, in a
  temporary set where it is first met; calls and stores through
  pointers between do not matter (ag31_c c2, c3, c5, c6, c8, c15, c16,
  ag31_e e2, e6, e8, e10, e12, e14, e16; written out by hand as a local
  the same code, ag31_d). A product's operands and a call's arguments
  are set ahead of the statement (c4, e10). Not: a plain store's whole
  right side (gold carries it in A, or reads the stored global back:
  c1, c13, e1, e3, e13), twice in one statement (e4), a global in it
  (e11), into a loop from outside it (gold hoists it, e7), inside an
  address, `~v` alone (ext CAN.c onCANTransmit: `t = R; R &= ~t; b &=
  ~t;` gives t no home in gold). A temporary given no register: the
  function made again without (gold's long ones in RL2, ag31_b f4, ext
  Flash2.c erase2, bootloader.c write, are the allocator's; a shift's
  count in R0 beside one, ag31_h). Not -O 4 nor -K SPEED (ext Uart.c
  Send_Pkt worse there). Runtime test rt/ag31_rt.c 24/24 right (four
  models, six levels). Ext: Send_Pkt, CreateAndSend_Pkt_UART0,
  DMA_restart, DMA_change_BAP_restart closer at -O 1, -O 3, -K SIZE (the
  last two now register choices only); exact counts unchanged; nothing
  worse. Left: register choices of the temporary (gold RW0 beside a
  shift by a variable, c12, e15; RW4 not RW0 for c4); a long product's
  operands (ag31_b f5); gold's copy forwarding (`a = x - 3; ... (x - 3)
  + 9` folded, c17) and loop hoisting (e7, ext timers.c
  decrement_timers, bootloader.c write's `wdata & 128`); a global in the
  value (ext dynamicmem.c sbrk keeps `brk_siz + size`, but e11 not).

## -O 3 loop guards, first trips and returns in loops (2026-12-31, agent 29)

Probes pa29 ag29_a-o; run time rt/ag29_rt.c SAME in all four models at
every level (wrong before with NOSINKGRD or NOGUCL4 set).
- Wrong code fixed, -O 3 and up: NOSINKGRD, a constant set before a
  for loop and sunk past the guard of a rotated loop when the body does
  not set it at its top level was left unset when the loop is not
  entered, though read after it (`DWORD sum = 0; for (i = 0; i < n; i++)
  { if (..) sum = ..; else return sum; } return sum;` returned junk for
  n == 0; ext global.c StrHexToLong_R, bootloader.c StrHexToLong); such a
  set now stays before the guard unless the first test is known to pass.
- Wrong code fixed, -O 3 and up: NOGUCL4, a word or byte constant put
  into a long guard (`for (i = 1; i < len; i++)`, len a long) kept its
  narrow type, so the guard compared len with AL and AL's old value in AH
  (ag29_j v1); NOGUCC2: a byte's constant widened twice to a long is made
  plain, the guard then `len > 0` as the original's MOVL / AND CCR,#124
  (ag29_i u1, u3, ag29_j v5; ext http_server.c https_calculatehash exact).
- NORETJO3: NOTHRRET (a return's own jump to the exit kept, not
  threaded) at -O 3, -O 4, -K SIZE and -K SPEED too; NOKEEPRET: late,
  the loop's end before a function's last `return x` (every return the
  same local) kept apart from the exit label (ag29_d f2, f3, ag29_f r1).
- NOBPDTMP: an unsigned byte's post-step in a while test, compared with
  a constant on either side, under a cast, as an && chain's first
  operand, or `n++` alone, copied to `.pd` as `while (n--)` was
  (ag29_e; ext bootloader.c puts_count `(count--) > 0`); not yet in a
  loop inside another (BPDTMPNEST takes it): gold copies there too
  (ext dns.c dns_eventlistener) but our registers then get worse.
- NOGSTEPIX: a known local's one step inside the entry test of a rotated
  while (`while (c = p[ix++])`, `p[ix--]`, `p[++ix]`, an int index, an
  && operand) made a setting first, its value the constant, a byte
  wrapping (ag29_g h1, h3-h9, ag29_o; ext util.c HexToBinD); NOGIXFOLD:
  the operations over it folded (`1UL << (number++ - 1)`, ag29_k c3,
  ag29_l); the assignment's NEGW kept (NOASTEPT's form).
Gold's own: a byte local stepped in a word register is not cut back
(ORIGINAL-BUGS 12) for `n--` either: `while (n-- > 0) ..; put(n)` passes
-1, and `n & 0xFF` is dropped too (ag29_m; gold and ours alike).
Open: puts_count's pointer in RW2 (DTB:) and dhcpc_read_n_bytes's long in
the frame are register choices (the allocator's); StrHexToLong_R's `c`
kept as a word in RW2 (allocator); CAN_GetRxBuffer needs a known value
carried into if arms and the dead first setting dropped across them
(ag29_k c1, c2, c4); masterReadNodeState is the address sum
`bus_id * 32 + i` shared by two arrays (ag29_n m1, m2), not a loop guard;
a `||` test's right operand stepped (ag29_o ix8); `while (p[++ix])` not
rotated (ag29_g h7); a void `else return;` in a loop takes a label more
(ag29_f r8); a guard's `n < m` with n known not substituted (ag29_o ix7).
Ext functions not deterministic between runs: CanOpenMain init.c
initCANopenMain at -K SPEED swaps two temporaries' registers on some runs
(master too).

- Non-deterministic output (predates the round): LH_NEST, the loop
  hoister's list of (copy, source) pairs, is keyed by the locals' addresses.
  A local dropped by a later pass left its address to a temporary made
  later, which then matched a stale pair and lost one use's weight, so two
  tied `.csb` temporaries swapped RW4 and RW5 (ext init.c initCANopenMain at
  -K SPEED, about one compile in eighty-five on the build host, never seen
  locally). LH_NEST's locals are now held alive (LH_KEEP) until it is
  cleared, and LH_NEST and LH_PAIR are cleared for every function, not only
  when the hoister runs. 1200 compiles in a row now give one output. Other
  thread-local maps keyed by VKey may hide the same fault; the check is to
  compile one file a few hundred times in parallel on the host.

## -O 3 unrolling of counted loops, sinks before guards (2026-12-31, agent 30)

Probes pa30 ag30_*. Fixed (wrong code first):
- NOSINKUNR, NOGRDSINK (named NOSINKGRD in pa30; kept beside the pa29 NOSINKGRD check, a set sunk only when both allow it) (wrong code, already in the base): at -O 3 and
  up a constant set before a `for` (`s = 0; for (i = 0; i < n; i++)`)
  was sunk past the loop's guard, so with n = 0 the value after the
  loop was never set; for a loop unrolled with a run-time count the
  set was lost altogether. Gold keeps the set in place: now sunk only
  when the loop's first test is known to pass or nothing after the
  loop reads it (ag30_y y1, ag30_x pf2, pf5, ag30_z3 z5, z6; ext
  StrHexToLong closer).
- NOSTRMW (wrong code): same_test's test went back past `INCW RW0`,
  so an unrolled `if (i < m) f();` sent each copy's skip past the next
  copies' steps (ag30_w w1).
- NOKDSIGN (wrong code, -K SPEED): a signed word divided by 2^k inline
  spread the sign by `>> 1` for every k; now k - 1 (-32767 / 8 gave
  -4096) (ag30_v v1-v5).
- NOCSTRV: `data[i] = f()` with register pointer and register or frame
  index: the call first, the address summed after, so the loop
  unrolls (ag30_g s1, ag30_a, ag30_c c3, ag30_d d7); global operands
  are still read first.
- NOKFVLH, NOBNDFOLD: a hoisted `n - 1` in an unrolled loop's init is
  set past the guard, or folded into n itself (`DECW`, `n += -k` for
  signed, as `MOVW A, #-1; ADDW`) when n is read nowhere else
  (ag30_q q1, q3, q4, q7; ag28_f r1-r5).
- NOKSTEPU: steps 2 up to 18 unrolled, the count by shift or DIVW
  (ag30_k k3, ag30_e, ag30_h); past 127 bytes gold reads through
  XCHW, not made.
- NOUNRLEADIF, NOUNRENDIF, NOUNRMKLOC: line marks of copies whose body
  starts or ends with an if (ag30_m m1-m3, ag30_f r6).
- NOPINCFAR, NOPINCIF: `*p++` in an unrolled body also for far
  pointers and in an if's test (ext flash.c FL_CheckEmpty exact).
Run time right in all four models at every level (rt/ag30_rt.c, trip
counts 0-33, steps 2-16, signed starts, divisions near -32768); the
base binary got 12 of those 24 wrong.
Open: register order in the unrolled i2c reads (data/numbytes swapped,
the allocator's); -O 4 forms of the folded bound (q*, r1, r4, r5);
putdec_, conv_dec (a call loop unrolled whole), ip_checksum_buf; far
byte `s ^= *p++` (ag30_p p3) not unrolled.
## -O 1 call values carried in A; RW6/RW7 beside longs (2026-12-31, agent 32)

Probes pa32 ag32_a-v, runtime test rt/ag32_rt.c.
- NOOPGF (-O 1 up; opt.rs forward): `x = f(); g op= x;` with op + - & |
  ^, x a word read only there (or an unsigned byte from an unsigned byte
  call), g a file-level word or byte, a pointer's target or a member:
  x has no register, its value is the operand from A (`ADDW _gw, A`,
  `ADD _gb, A`, `ADDW @RW0+4, A`; ag32_g g5-g7, ag32_h h1-h8, h10,
  h13-h16; not * nor >> h11, h12). Before, ours stored it to a register
  never read. Far data: not through a pointer (its address is made in A
  first; it gave `SUBW A, A` for `p[2] -= d` in LARGE).
- NOIFLAND: `x = f(); if (x == 0 && ...)`, `||` likewise: the first
  operand's first leaf, x carried in A (ag32_p p1, p2, p5, p7, p8, p12;
  not a value p9, nor a loop's test p11). Words and bytes only: gold
  does so for a long too (p3, p4, p10, ext sdo.c/pdo.c objDict), but with
  RL0 freed our allocator gives RW6 to what gold keeps out of RW6/RW7
  beside a long (below), worse in ext sdo.c writeNetworkDict/proceedSDO.
- NOCMPLINA (wrong assembly before, every level from -O 1): a long
  call's value carried in A compared with a constant came out as `MOVN
  A, #5; ZEXTW; CMPL A, A`, which fasm907 rejects (E4535A); now `CMPL A,
  #5` (ag32_q q1, q3, gold the same).
- Ext: no function changed at any level; corpus, r955, r967 unchanged.
- Left, the allocator: in a function with calls that works on a long
  integer value anywhere (a long variable read or written, a long
  operation, a long call's value used; not a constant argument, nor a
  long call's value thrown away, nor a long never used), gold puts no
  named word or byte local, pointers too, nor a parameter's stand-in in
  RW6/RW7: they go to the frame (ag32_a itoa's shape, ag32_d, ag32_e
  e2-e5, ag32_r r2-r9, ag32_s s1, s2, s5-s9, s11; not r1, s3, s4, s10).
  Tried as a bar in the register choice: right for the probes and ext
  tcp_connect exact, itoa, ltoa, udp_send, process_tcp_out, Inputhex
  closer, but sendPDOevent, readNetworkDict, CAN_SendMessage,
  ServiceBootloadUpd, ip_check_cs, process_udp_in worse, as what gold
  does with the freed values differs (gold propagates `cs_cnt++`
  constants, keeps `pSize = &size` as an address temporary, hoists
  `0x1400 + i`). Not landed. Also seen: a call's value read twice next
  in a nested loop, no call between, is a temporary in RW4 to gold
  (ag32_f f1); deep loop nests rank a parameter or a local read once in
  the innermost loop below the outer counters (ag32_u u3, not 10x per
  level); a leaf with five nested counters keeps only RW2, RW4-RW6
  (ag32_t t0, and with a long only RW2, RW4, RW5).
- NOGDW3 (-O 1 and up; opt.rs allocate_w0, weights from cse_globals):
  a kept global address (.g) used in a loop, against a named word
  pointer used in a loop, or against any named local when the address
  is used in a loop within a loop: both sides weighed as their
  references times one plus three for each loop they sit in (1, 4, 7),
  the address's less six; the heavier first, at a tie the address
  before a non-pointer and after a pointer; a byte local after the
  address (gold probes pa33 ag33_a, d, h, i-l, n). Wider scopes break
  the corpus: a byte local in a loop goes before the address in
  sio_parse and sq_check_data but after it in ag33_m, unresolved; a
  word local outside a pointer's case moved ext receive_line_echo
  away. NOCSESBRA (codegen, every level): the A-reload scan that makes
  `MOVW RWn, #LI_k` direct goes past labels and through BRA to its
  label. NOCMPGRV: a register local against a word global through
  its kept address is `CMPW A, @RWn`. NOGWCMP: the same for an
  unsigned short so re-typed. Runtime test rt/ag33_rt.c 24/24 right
  (four models, six levels); ptrgen and structgen 37001-37060 960/960
  right (-O 1, -O 3, -K SIZE, -O 4; SMALL, LARGE). Ext: tcp_poll exact at
  -O 1 (300 lines to 0), and tcp_getfreeport and udp_getfreeport about
  half their diff at every optimising level; exact counts otherwise
  unchanged; nothing worse. Left: what remains in getfreeport is
  `if (x == s) return 0; return x;` shaped as `BRA L; L:`; byte local
  against .g (arp_manage); write_spi_reg (gold gives the .g RW1 and
  i RW0 there, the other order in ag33_t k2/k3); the parse_cmd family
  (.g set late in RW2); gold splitting a .g's range around a loop
  (ag33_c f4, f5).
## Wrong code: an arithmetic temporary set inside an expression; a long shifted past RL0 (2026-12-31, agent 37)

Probes pa37 (longgen g17028, ag37_r3, ag37_r9, ag37_z1, var/ag37_v*).
- Plain fix (opt.rs allocate_w0, the inner-def interference): a
  cse_arith temporary (.ar) set inside a statement's expression now
  interferes with what the expression reads after it, as .cse2 and .csg
  do. Before, `ga[k % 5] = ((-k >> (t = k & 15)) & M) + (*lp & M); u &=
  (gb[k & 3] - u) >> t;` gave t RW0, the low word of lp's RL0 (far
  data), at -O 1 and -K SIZE in COMPACT and LARGE (g17028 line 11, ga[3]
  written wrong by an earlier f4 call). The function now comes out as it
  did before cse_arith (NOARCSE): made again in the frame, as no
  register is left for t. Gold keeps lp in the frame and t in RW1; not
  matched.
- NOSHVRL1 (wrong code before, every level, COMPACT and LARGE): a long
  shifted by a computed count, the long kept while the count is made,
  with RL0 held (far data's pointer for a byte or word store) was kept
  in RL1, over the frame pointer RW3; now RL3, as gold (ag37_z1 exact at
  -O 0).
- Runtime: g17028 and the reduced forms 72/72 (four models, six levels);
  27 variants (byte, word, long; default, near, far; three shapes) right
  in all models but far data in SMALL and MEDIUM, which the test link
  does not place (gold's own code gives the same wrong output there);
  longgen 41001-41120 1440/1440 (COMPACT, LARGE, six levels). Corpus,
  r955, r967 unchanged.

## -O 3 folded copies, sinks into a then arm, two wrong codes (2026-12-31, agent 34)

Probes in mg/pa34 (ag34_*.c); runtime test rt/ag34_rt.c.
- NOCNTCASE (wrong code, -O 3 and up): the previous function's
  NOFIRSTCNT saving was taken back after this function's case labels
  were numbered, so a later label got a case's number again; a switch
  lost whole arms (ext Terminal.c build_cmd lost its ABORT and default
  arms; ag34_z, ag34_z3). Now taken before them, as NOMIXCH's is.
- NOUNRKFOLD, NOTCLSEG: a constant-count loop whose variable is read
  only as an index, `p[v]` or `p[v +- k]`, unrolled with the index
  folded into the address (`p + v + (k + j*step)`) and one step of
  k*step after the copies (putdec_, conv_dec exact; ag34_a-c). A word
  index only: one widened for a far pointer's sum (-model LARGE) stays
  as before (ag34_lg; that version left the index unextended, wrong
  code caught by rt/ag34_rt.c before it went in). NOTCLSEG: a
  temporary placed by its segments no longer forces the rolled rebuild.
- NOUNRKEIF, NOUNRKORD: the line marks of folded copies whose body ends
  with an if, and the order of a mark pair at the same jump (ag34_d,
  ag34_f).
- NOXORPINC, NOPNBODY: `s ^= *p++` / `s += *p++` unrolled, also with a
  body that is just the statement (ag34_p p3, ag34_q).
- NOLHD2O3: NOLHDISP2's two rows from one product at -O 3 too
  (InitNDD21 exact at -O 3).
- NOSINKXRET, NOSINKTARM: a constant set not sunk past a return; `x =
  k; if (c) {..} else { x = e; }` sinks into the then arm so the arms
  share the store (dhcpc_run; ag34_k, ag34_m).
- NOUCMP0: an unsigned word or long tested `< 0` or `>= 0` is known
  from -O 3 (demo main; ag34_u); NOEHSWCMP puts that test's line after
  the switch compares that follow it.
- NOCMPSHB: a compare of unsigned bytes cast to short then int reads its
  operands as written, like the cast to int (scan_line; ag34_t).
- NOESWLN: a hollow switch just after code gives its own line and its
  first arm's before the break's, set aside like an empty if's: after
  the block's next branch, before its next label, or in place; at an
  arm's end, its own line before the jump and its arm's line after
  (ag34_sw q1-q7, ag34_sm, ag34_sl, ag34_w; NSCDataStore).
- NOBOCSCLR: brk_only_cs cleared per function (pointer-keyed).
No new temporary kind, so no NOINNERDEF entry. Checks: corpus 4x
1659/1659, r955 1734/1734, r967 1875/1875, modgate no LOST, mg 960/960,
mgd 1200/1200, flowgen 360/360, callgen 360/360, longgen 960/960, rt
72/72 (the base got build_cmd's switch wrong at run time).
Ext: O3 540 -> 542 exact (label 31 -> 35), O4 and -K SPEED 516 -> 517
(29 -> 33), -K SIZE 585 -> 587, O0 and O1 unchanged; no function worse.
Open: `.g` addresses kept in a register across unrolled copies (5 uses
or more) and msDelay's address CSE (both the allocator's); ip_checksum_buf
frame order; the unroll factor for 34; else-label numbering beside a
hollow switch.
- Agent 36 (-O 1 survey classes 1-4, probes pa36). NOLPZX (codegen
  cast, -O 1 and up): a long read through a pointer or a register
  pointer's member narrowed to a byte is loaded whole and EXT/ZEXT'd,
  not read as its low byte (ag36_a, b, v; arp_send_req). NOUBCZX: a
  register local just set from an unsigned-char call's value needs no
  ZEXT when passed on (ag36_c, d; tcp_init). NOARGLCALL (NOFARLCALL in
  far data): a single long argument that is a call, or a sign-changed
  long call, is made in its turn, not first into RL0 (ag36_o, p, r, s).
  NOARGLSGN (NOFARLSGN): one sign-changed long argument that is not the
  last and is worked out (Bin, Un or a widened non-plain value) is made
  first and held in RL0; in far data not over a Deref or Member, whose
  address gold makes first (ag36_t; PrintTimerService). NOCMPLKA: a
  long member or deref against a non-zero constant is `CMPL A, @RWn`
  with the constant in A and the branch swapped, the member offset
  folded into the symbol (ag36_w, x; https_loadbuffer). NOEIFIO: an
  empty `if` whose test is pure apart from volatile or IO reads inside
  a bit-field member is dropped like a pure one, its lines placed late
  (ag36_ae, af, ah; tem). NOOPRWA (opt.rs, -O 1 and up): `MOVW RWn, A;
  MOVW A, RWm; OPW A, RWn; MOVW RWn, A` for ADDW, ORW, XORW and ANDW is
  `OPW RWn, A`, with `MOVW A, RWn` only if A is read after (ag36_ai;
  tem). Runtime test rt/ag36_rt.c 24/24 right (four models, six
  levels). Ext exact counts unchanged at every level. Better: tem,
  PrintTimerService, arp_send_req, https_loadbuffer, tcp_init and
  process_udp_in at every level. Worse by 1-2 lines: ip_construct_cs,
  ip_check_cs, tcp_check_cs and process_tcp_out, all from NOLPZX's ZEXT
  before a register-saved argument; gold has that same ZEXT in those
  statements, and ag36_v x1 is exact only with it. Left open: the
  induction temporary (gold makes `i + 1` once at the loop top and
  sets i from it at the end, ag36_ak h1-h3, h5, h6; heartbeatMGR); a
  known-first-test BRA kept in an inner loop through a struct pointer
  after an earlier loop (ag36_aa-ac; arp_get_response); gold splitting
  `cmd = f(); cmd += f()` into its own temporary (smtpc_eventlistener);
  gold dropping dead stores to local arrays (ag36_ab k9-k11) and
  volatile bit-field statements (ag36_af f2); an empty `if` on a plain
  volatile read kept as its read alone (f4-f6, f10, f11); MULUL for a
  long index (m2); class 2 address forms (onCANReceive, resetSDOline,
  https_init/run, GetPak_Uart) not reached.

- Wrong code, -O 3 and -K SIZE (from NOSINKTARM, caught before merging):
  `x = k; if ((x = e) != c) { .. } else { x = f; }` had `x = k` moved into
  the then arm, overwriting the value the test had just stored. The rule
  checked the test with mentions(), which counts reads only; a test that
  assigns x (or steps it) now stops it. mix6 n9373 (LARGE, MEDIUM).
## RW6/RW7 beside longs, with the pieces it needs (2026-12-31, agent 35)

Probes pa35 (ag35_f, g, h, k, k2, k4, m, p, q, r, e, s; rt/ag35_rt.c).
- NOCLNG67: agent 32's rule. In a function with calls that works on a
  long integer (a long variable, member, deref or call value, not a
  constant, a discarded call value, the index arithmetic of a far array
  nor a hoisted far address: NOWOLVAR, mod lcd_draw_sw_beep) or unused,
  named word and byte locals, parameter stand-ins and `.lh` stay out of
  RW6/RW7 (local-address temporaries still go there: tcp_listen).
- NOCL67PNL: not a named pointer in a function with no loop (ext
  CAN_SendMessage; gold ranks the stand-ins there in a way not found).
- NOKARGSTEP: `f(c, n++)` with n a known constant is passed the constant
  and the store comes first as its own statement (ag35_f f3, f4, ag35_g
  g4-g6: the cs_cnt++ shape).
- NOWH1LIVE: the head of `while (1)` is not live after the loop (ag35_h
  h2).
- NOSWHLOOP: a switch-tested local is not held through the body when the
  body reads it inside a loop (ag35_k k1-k3, k2 k6-k9, k4 q4, q6).
- NOLDEFRANK: a named long used in a loop, read and never shifted,
  multiplied or divided goes to RL0 when it outweighs every named word or
  stand-in live at its defs (ties go to the word); with none such the old
  NOLONGRANK test decides; when outweighed, NOLONGRANK still decides
  (ag35_p, q, r, e; ext sendPDOevent).
- Ext (exact functions, base → new): O1 615 → 617, O3 540 → 542, KSIZE
  585 → 585, O4 516 → 516, KSPEED 516 → 516; many large drops (the
  checksum, tcp, udp and dns listeners, sendPDOevent, ServiceBootloadUpd,
  tftps_eventlistener, f_can_send). Left worse: ObrCmd (MB96F330) +6 at
  O1 and O3 (a byte stand-in gold gives RW2 goes to the frame),
  dns_eventlistener +2 at O3, O4 and KSPEED (dns_nscount gold puts in
  RW6), canRcvHardMB90591 +2 at O4 and KSPEED (gold copies the byte
  parameter into RW2 then ranks pM RW0). Mod: no function lost (1626/1632
  at O1-KSPEED, as before).
- Open: ag35_c c5 (a long set only in the loop) comes out with every
  local in the frame at -O 1 before and after this; gold uses registers.

## Agent 38: -O 3 late label numbering in ext files (pa38)

Label-only ext functions at -O 3, -O 4 and -K SPEED, by where the
numbering first drifts. New rules (gold probes pa38 ag38_*):
- NOELJARM (wrong code): the else numbered before the end (elast) only
  when the if sits directly in an arm that ends in a jump, and not when
  the else is a bare `return;`. Before, `while (g3) h(); if (g2) { h(); }
  else return; h();` in a late void function named L_42 twice and
  placed the L_66998 placeholder (ag38_zb 2, 3, ag38_zc 5, ag38_zd 1).
- NOWGBK1: a while guarded by the set before it (`rs = f(); while (rs)`),
  not a first-thing one: any break gives one label more (ag38_c, ag38_d,
  ag38_e; GetDataWare). NOZTGALL makes the old ZTG3 ztest default at
  -O 3 (ag38_we), and NODOBRKL makes NOWDBDO's do-break count the default
  (pa24 probes); both were needed so that OWSearch's first pass and late
  pass still balance with NOWGBK1.
- NOTOPASMJ, NOTOPASMN: a `#pragma asm` block right after another
  is joined to it (no new section header, no label). At late levels
  each block line owes one late label, less one for a block that starts
  a run.
- NOFNASMLB: a function whose body is only `__asm` statements owes late
  labels: 2 for two statements; n+1, plus n+3 at its place in the late
  order, for n >= 3 (set_stack).
- NOASMTHL: in a file with any asm text, an if skipped by thl_ne still
  takes its number (ag38_md, ag38_me, ag38_mf, ag38_m 4-6;
  write_MHX_com).
No new temporary kind, so no NOINNERDEF entry.
Open: a loop with no test left by a break inside another loop is
counted 3 labels high in the late pass (ag38_o, ag38_oa 2, 3, 5, 6, 8;
ObrCmd's CMD_READ). Treating it like a lone one (awclab) fixes the count
but breaks its lines (`._LINE` of the break and of the outer for), so it
was not kept. SDOmGR's first pass is 4 short (sdo.c); NDD22 is the
allocator's; PakUart, uart, pop3, udp, appLED not looked at.

- Wrong code, -O 1 and up, far data (from NOARCSE, on master since ae76399):
  the NOINNERDEF interference only joined `.ar` with what the expression
  reads after it in source order, but a long division makes its divisor
  first: `.ar = k & 15` in the divisor took k's register (RW2) and the
  dividend's `-k` read the temporary. `.ar` now interferes with every local
  the expression reads (NOARALL). longgen g17797 (COMPACT, LARGE).
## -O 1 indexed read-modify-write, CSE-if element operands, the induction temporary (2026-12-31, agent 39)

Probes pa39 (ag39_a-l, ag39_ak = ag36_ak). All in codegen.rs unless noted.
- NOVIXINPL: at -O 1 and up a volatile element at a register-variable
  index in RW0-RW3 is changed in place (`INC @RW0+sym`), not loaded,
  changed and stored (ag39_b, c; SendFifoCanMsg). ix_rmw now takes
  volatile non-IO elements, only with the index in RW0-RW3 (@RW4-RW7
  take no symbol: the NOLEGSYM2 retry put whole functions in the frame).
- NOIXRSUB: a byte `-=`/`--` on such an element outside loops is `DEC m`
  for 1, else `MOV A, #k; SUB m, A`; inside loops gold keeps
  `MOV A, #-k; ADD` (ag39_f, g, h; kernel.c ser_next).
- NOBIXMOPV: a plain word or byte variable operand of `+= &= |= ^=`
  is `OP @RWn+sym, A` after loading it (ag39_h, i).
- NOCSIFWMEM (mem_operand): a word integer element at a CSE-if `.cse`
  index in RW0-RW3 is a memory operand too, as NOIFIXMEM does for bytes
  (ag39_j). NOCMPCSIF (compare_body): a word variable against such an
  element is `MOVW A, var; CMPW A, @RWn+sym` (ag39_j5).
- NOVOLMFIRST (binop_rest, beside NOVOLLFIRST): a word member of a
  volatile or IO variable counts as the volatile side, so it is read
  first, unless the other side is an element at a register-variable
  index (ag39_k, k2, k11; CAN_ReceiveMessage).
- NOINDTMP (opt.rs ind_temp, -O 1 and -K SIZE): in a for loop stepped
  by `i++`/`i--`/`+= 1`/`-= 1`, or a while loop ending in such a step,
  with i a plain local not written in the body (no continue, goto or
  label), the first top-level statement or if test that holds `i + 1`
  (`i - 1`) gets `.it = i + 1` ahead of it, later values read `.it`,
  and the step is `i = (i, .it)`; the comma keeps i live to the step,
  as gold does not give its register away (NOINDLIVE; heartbeatMGR).
  NOINDINC: when i is read nowhere after that statement and the value
  is there once, it is `++i` in place and the step goes (ag39_e e1-e20,
  ag36_ak h1-h6). Not for `x = i + 1` alone (gold case C) and not
  inside an address: `buf[i - 1]` has the -1 folded into the
  displacement (bootloader.c conv_dec, putdec). `.it` is in the
  NOINNERDEF list.
Checks: corpus 4x 1659/1659, r955 1734/1734, r967 1875/1875, modgate no
LOST, mg 640/640, mgd 800/800, arrgen + structgen 43001-43060 720/720,
longgen 53900-53959 960/960, rt/ag39_rt.c 24/24 (four models, six
levels; a first version used a byte loop that wraps, which gold also
gets wrong at -O 3: ORIGINAL-BUGS #12).
Ext exact counts unchanged at every level (O0 846, O1 615, O3 542, O4
517, -K SIZE 587, -K SPEED 517). Better: f_can_receive, SendFifoCanMsg
(both files), CAN_ReceiveMessage and CAN_SendMessage at -O 1 and up,
heartbeatMGR at -O 1 and -K SIZE (103 -> 101); none worse.
Open: onCANReceive_0/1 (allocator: box and the `.csb` in RW0/RW7, gold
the CSE in RW0); https_init (gold keeps `i*16` one CSE over the loop
body across `if (soch < 0) rs();`, ag39_d f1); https_run (a static
`ses*16` CSE across if tests and arms); resetSDOline (row sum in RW4,
copied to RW0 before the loop); GetPak_Uart (frame-spilled CSEs);
SendCanBuf/_R (msg.len kept in RW4 then a frame slot as the loop bound);
heartbeatMGR's remaining diff is register and frame order; ag39_i
f3-f11 have the index in RW4 where gold has RW0.
## A long's room beside the words, kept addresses across a switch's cases (2026-12-31, agent 40)

Probes pa40 (ag40_a-e, g, k-o; ag40_35p, q, r, e are agent 35's probes
re-run; rt/ag40_rt.c). Symbol placements matching gold over these
probes: 53 of 141 before, 86 after.
- NOLROOM: in a function with calls that works on a long (NOCLNG67's),
  a named long live over a call whose rivals for RW0-RW2 (the named
  words, stand-ins and kept global addresses it meets, a long counting
  two) leave it a pair: RL0 whatever their weight, no NOLDEFRANK or
  NOLONGRANK ranking (ag40_d d0-d5, ag40_e d0-d10, h0-h10, ag40_g g5:
  `adr` over a loop beside one counter of any weight; not g2, g3, where
  two words meet it). One not live over a call is left to RL2 as before
  (ext util.c putBIN_lword).
- NOGIVLSOFT: NOGLOCIVL (a named local over a call whose extent meets a
  kept global address's) is now only a preference where the flow has
  them apart: another register first, the address's when no other is
  free (ag40_a, ag40_c c3: gold's `j` shares RW0 with `&cnt` across a
  switch's cases when RW1/RW2 are taken; sbus_step not, RW2 being free).
  The address itself, ranked after the local, is kept off its register
  as before (ext global.c ObrCmd_R, the watchdog's address set late).
- NOLDARGW: NOLDEFRANK weighs the words at a long's sets with a read only
  inside calls' arguments counted at three tenths (ag40_l x0-x8, ag40_n
  c2, q0, r0, ag35_c c1-c4, c6: `ind`, passed to calls only, loses RL0 to
  the long; compared, it keeps its register, ag40_n c6, c12). Still
  wrong: ag40_m (ind passed 12-26 times more, gold still the long).
- Wrong code fixed (before this work too, every model and level from
  -O 1): a byte store through a scaled index made the address in the
  index's own register (NOCFIX's `MOVEA RWn, @RWn+sym`) whenever any
  `~pi` temporary had that register, not only when the index was the
  `~pi` itself; a named index sharing the register with another
  statement's `~pi` was then lost (rt/ag40_rt.c a1: `buf[j] = rd(...)`
  with `j` read again after). Now only when the `~pi` is in the address.
- Ext: no function's diff count changed at any level (exact O1 617, O3
  544, KSIZE 587, O4 517, KSPEED 517 before and after); corpus, r955,
  r967 unchanged.
- ObrCmd (MB96F330), the real condition: not the stand-in bar. Gold's
  stand-in for TypeInterf sits in RW2, inside the bar; what differs is
  that gold keeps two loop addresses at entry (the watchdog's in RW0 and
  CountReadComm's in RW1, ours only the first: NOGLOOPMAX's "heaviest
  only"), puts the stand-in before `j`, and lets `j`, `st_send` and
  `crc` share those two registers across the switch's cases (now
  possible with NOGIVLSOFT). Letting every loop address go first
  (NOGLOOPMAX=1) makes ObrCmd 297 → 280 and dhcpc_send_message exact,
  but parse_cmd (three copies), ObrCmd_R and pop3c_eventlistener worse;
  the heaviest of the loop ones only, as a rule, the same mixture. The
  same stand-in shows in wait_mks's diff (ObrCmd's ._FPARAM lines).
- Left: c5 and the ag35 p-series (p2_0-p2_2, p3_0, p3_1, p4_0, q, r
  series): ours gives `d` RL0 through NOLRANKNS where gold weighs it
  against `s`, `i` (a short-lived long, set only from calls, loses to
  words heavier at its sets: threshold the lighter word's weight); in
  the x-series, the long live round the loop, gold gives RL0 even
  against a word four times heavier passed to calls. ext arp.c arp_add:
  its pointer parameter's stand-in (gold RW2) is lost because the last
  retry (a `.csgm` long with no register, not removable) reallocates
  with no stand-ins at all. dns_eventlistener and canRcvHardMB90591 not
  reached.

## Wrong code: values set inside an expression made out of source order; conditional sets as kills (2026-12-31, agent 42)

Probes pa42 (rt/ag42_nm1, ag42_nm2_0..10, ag42_tk, ag42_ck, ag42_g17797,
ag42_or; vgen.py, 200 generated programs in vg/).
- NOUNSEQ (opt.rs allocate_w0, the inner-def interference): any local
  set inside a node's expression (named or a rule's temporary) now
  interferes with every local the expression reads before it in source
  order too, unless that read is sequenced before the set: inside the
  set's own value, the left of &&, || or a comma, a ?:'s test. order()
  is walked again (order_seq) keeping each event's sequencing ancestors.
  Wrong code before, at every level from -O 1 and in all four models:
  `r = k + (x = (g & 15) + 1)` with k dying there gave x k's register;
  the code makes the right first and then `ADDW A, RW4` read x (gold
  makes the right first too, x in RW5). The same held for most word
  operators with a plain local on the left, the call `sink(k, (x =
  ..))` (arguments made right to left), word / and % with any left,
  `(unsigned char)k == / * (..)`, and long division (DIVL makes the
  divisor first: longgen g17797, which NOARALL fixed for .ar alone).
  Orders found by probes (ours, NOUNSEQ=1, runtime ag42_nm2_*): right
  first for word ops with a plain local on the left, word DIVU/MODU
  whatever the left, a byte-cast left with == * / %, long helpers, and
  call arguments; left first for a computed word left (k + 1, k * 3,
  k & g, k >> 1, k ^ g, ?:) with + - * & | ^.
- NOUNSEQUN: the exception gold needs, `~k op (..)` and `-k op (..)`
  with op + - & | ^ on words, the right calling nothing: the left made
  first into a scratch register (u6b u6_rx_discs2, `(~m1 & (.cse2 =
  u6_slots_lo & 0xF)) || ..`, .cse2 in m1's register; ag42_nm2_1/2 right
  with the exception).
- NOCONDKILL (opt.rs flow): a named local set only on some paths through
  a node's expression (the right of && or ||, one arm of a ?:) is no
  longer a kill, and stays live into the node; a rule's temporary still
  is (they are read only where set). Wrong code before, -O 1 and up, all
  models: `x = 9; r = k || (x = g & 15); return r * 7 + x` dropped
  `x = 9` (ag42_ck c1-c10; gold keeps it, ag42_or).
- No temporary kind (.cse2, .ar, .it, .csg, .kd, .km*, .ct*, .lc) was
  seen sharing a register with an earlier unsequenced read in 540
  generated programs (longgen, callgen, miscgen, ptrgen, localgen,
  flowgen, arrgen, structgen, narrowgen 54200-54259, DBGUNSEQ with
  NOUNSEQ=1), only named locals; the corpus has one such site (u6b).
- DBGUNSEQ prints each set and earlier unsequenced read not apart
  (SAME when in one register); DBGCKILL prints conditional-only sets.
Checks: mg 640/640, mgd 800/800 (LARGE, MEDIUM; -O 0, -O 1, -O 3, -K SIZE);
longgen 54200-54319 and callgen 45001-45060 3600/3600 (four models, -O 0,
-O 1, -O 3, -K SIZE, -O 4); rt and vg 5160/5160 (four models, six levels).
Ext output unchanged at every level (O0 846, O1 617, O3 551, O4 521,
-K SIZE 587, -K SPEED 521); corpus, r955, r967 unchanged; modgate no
LOST.

## -O 1 a static array's address values kept, set where first met (2026-12-31, agent 44)

Probes pa44 ag44_a-h, ag44_bx, ag44_cx, ag44_hx, ag44_qd5, ag44_qd6x;
runtime test rt/ag44_rt.c. Of the -O 1 ext functions whose first
differing hunk (registers masked, prologue and debug lines skipped) is a
kept address set (`MOVW RWn, #_g` or `#LI_n`): the parse_cmd family
(global.c parse_cmd, bootloader.c parse_cmd, Terminal.c parse_cmd_t),
dio.c main, sbrk (a value of a global, NOARCSE's), bootpc_run (constant
indexes after `i++` propagated), and register ranking of a `.g` against
locals (OWSearch, receive_line_echo, DriverCanOpen,
CreateAndSend_Pkt_UART0, DriverNDD, dhcpc_send_message, write_spi_reg,
arp_manage, ObrCmd_R).
- Gold keeps a static array's address used as a value (a call's
  argument, `p = a`), not an element's base, in a temporary set where
  the first such use is made whenever its statement is (not on the right
  of && or ||, nor in a ?:'s arms), read from there by the uses that
  follow in its statement list and in the arms of an if whose test holds
  it; uses not reached past it (both arms of an if, what follows an if
  holding uses only in its arms) each list on its own (ag44_c c3-c12,
  ag44_g, ag44_h, ag44_f in loop bodies too). Two uses or more, five and
  more too (not from entry: ag44_c c6, c7, ag44_h k1-k6). The set is in
  place (`MOVW A, #LI_n; MOVW RW0, A; PUSHW A`) when the statement makes
  the address first (a call's last argument), else ahead of the
  statement or the test (`MOVW RW0, #LI_n`; ag44_b h2, ag44_d d6).
  NOACLATE (cse_addrval, opt.rs ac_region): first met in an if's test,
  inside a nested block, or five times and more. NOACARGSET: the
  earlier path's set ahead when the first use is not made first.
- NOACELEM: its elements reached too (ag44_qd6 r8, ag44_d d3, ag44_c
  c11, ag44_a f5); cse_globals no longer counts the uses so taken
  (AC_SUB), only the set. NOACGW: not when its elements are reached at
  constants four times or more (kept from entry by cse_globals as
  before: ext CreateAndSend_Pkt_UART0; gold then copies the kept address
  into a second temporary, ag44_d d1, d5, but in the frame there).
- NOACEXT: an external or global array's address is not kept so at all
  (ag44_bx h1-h9, ag44_cx, ag44_qd6x r1-r8: made each time, or kept
  from entry by cse_globals at five and more, ag44_hx k1; ext can.c
  DrawCanStatus); before, the 2-4 use form was made for those too.
- NOACINNER: `.ac` set inside an expression joins the inner-def
  interference list. NOACORD: two arrays' sets ahead of one statement
  in the order the arrays are first written there (ag44_m m1, m2).
Ext at -O 1: Terminal.c parse_cmd_t 170 → 22 lines, global.c parse_cmd
164 → 153, bootloader.c parse_cmd 175 → 165, dio.c main 32 → 28
(register names only now); exact counts unchanged at every level (O0 846,
O1 617, O3 551, O4 521, -K SIZE 587, -K SPEED 521), nothing worse;
corpus, r955, r967 unchanged; modgate no LOST. Run time: rt/ag44_rt.c
24/24 right (four models, six levels); mg 640/640, mgd 800/800 (LARGE,
MEDIUM; -O 0, -O 1, -O 3, -K SIZE); ptrgen and structgen 47001-47060
960/960 (SMALL, LARGE; -O 1, -O 3, -K SIZE, -O 4); longgen 54500-54559
960/960 and vgen 47101-47200 1200/1200 (four models).
Left: the two parse_cmd's `i_str` kept address that gold does not keep
(NOGLOOPMAX's loop-first choice: i_str heavier than cmd_type there, not
in Terminal.c; agent 43's area); `if (++i < i_str)` copied through RW4
in gold (all three); the temporary's register against locals (gold
reuses a dead local's, ag44_a f2, ag44_qd5 q1, q2; RW7 in a loop,
rt f7); a set inside a while's test, made each trip (ag44_c c9); gold
drops `if (n == 0)` after `n = 4` for a static n (ag44_g g7);
write_spi_reg's `.g` from loop-indexed reads gold counts there but not
in parse_cmd.
## Kept addresses for a loop weighed by depth, a second one kept, index plus constant forms (2026-12-31, agent 43)

Probes pa43 (ag43_a-n for the kept addresses, ag43_h-j for the
address forms, ag43_k, l for arp_add, ag43_q-x for dns_eventlistener;
rt/ag43_rt.c).
- NOGDEPW: the loop-first test for kept global addresses (NOGLOOPMAX's
  "heaviest only", NOPLOOP's `.p` too) weighs each address by
  cse_globals' GW3 (each reference one and three more per loop it sits
  in), not its plain weight (ag43_d f8, f9, f13-f15: an array read in two
  loops ahead of a scalar compared 7-12 times outside; corpus af.c
  af_store_freq at -K SIZE). ext dhcpc_send_message exact at -O 1, the
  parse_cmd family better at every level.
- NOGLMAR: an address within two of the heaviest also goes first, the
  two then by their plain weights (ag43_m f8, ag43_n f2-f5: the
  watchdog's address RW0, the counter's RW1, as ObrCmd; five apart not,
  ag43_n f4, corpus kernel.c timer_start).
- NOGODEEP: NOGDW3's address-against-local weighing by w3 now also when
  the local (a byte too) is used in a loop within a loop and the address
  is not the heaviest (ag43_m f4, f6, ag43_n f1: the inner loop's
  counter before the lighter address).
- NOGNAMIX: `.g + i + k` with `i` a named register local: the address,
  the index added, the displacement kept (ag43_j j1, j3; dhcpc's
  unrolled clearing loop at -O 3). NOREGIXK: `p[i + k]` / `p[i - k]`
  (pointer and index in registers, k 1-127; less only for a signed
  index): `MOVW A, p; ADDW A, i; MOVW RWt, A` then `@RWt+k` (ag43_j j2,
  j4; ext PakUart.c GetPak_Uart's `pData[nLen - 2]` keeps the old form).
- Wrong code fixed (a build failure, before this work too): `NOT
  ADB:LI_n` (a far static byte's `~`) had no size and was taken for two
  bytes, so a short branch over it went out of range (rt/ag43_rt.c m1,
  m2: LARGE and COMPACT, -O 0 to -O 4). NOSZUN: unmeasured NOT/NOTW/
  NEG/NEGW forms take each other's size, a bank prefix one more.
- Ext exact: O1 617 → 623, O3 551 → 557, KSIZE 587 → 592, O4 521 → 526,
  KSPEED 521 → 526, none lost. ObrCmd 297 → 236 (O1), 448 → 359 (O3),
  271 → 208 (KSIZE), 537 → 422 (O4/KSPEED); wait_mks exact at O1, O3,
  KSIZE; ReadAdc 106 → 42, write_spi_reg O1/KSIZE 137 → 15. Higher counts:
  write_spi_reg O3/O4/KSPEED 161 → 173 and DriverNDD KSIZE 700 → 734
  (label numbering only: label-normalised 15 → 15 and 404 → 380).
- Left: in ag43_m f3, f5, f7 gold keeps a second address, set at entry,
  that ours does not get a register for (ordered after the loop's
  `~pi`; giving it a place first changed nothing). arp_add: gold is
  always q RW0, i/j RW1, the stand-in RW2 (ag43_k, ag43_l); ours puts
  the stand-in first through NOPACROSS and then loses `.csgm` RL0; no
  single rule found.
- dns_eventlistener: at -O 1 gold and ours both have dns_ancount RW2 and
  dns_nscount in the frame; the difference is tmp_int RW0 / tmp_byte RW1
  (ours the other way). Probes ag43_t-z: with one named byte and one
  named word meeting, gold gives the word RW0 whatever their weights (a
  byte loop counter twenty times heavier, ag43_x v1-v3, v8, ag43_v
  v3-v11, ag43_y v1-v8, ag43_z v1, v5-v7); two bytes or two words by
  weight (ag43_x v4-v7); but with a second byte in the loop the bytes
  come first again (ag43_z v2-v4: x RW0, z RW1, y RW2). "Word before a
  non-index byte" as a rule (tried, not kept) matches every probe and
  dns_eventlistener's q-variants but loses 7 corpus functions at each
  of -O 1, -O 3, -K SIZE (af_merge_heard, pnl_knobs, key2_event,
  key2_send, tuner_fm1/fm2_preset_store, tuner_ast_insert: several
  bytes, the word last). It looks like a two-variable case only. At -O 3
  and -O 4 gold has both counts in the frame.
- canRcvHardMB90591 not reached (its pM-before-byte shape looks like
  the same word-before-byte rule).
## Agent 41: more -O 3 late label numbering in ext files (pa41)
Carries on from agent 38 (gold probes pa41 ag41_*). New rules:
- NOAWNESTB, NOAWNBRK, NOASMNBRK: a loop with no test inside another
  loop or a switch is numbered as a lone one, and its breaks' label goes
  where a break's would; a break right after it gives no label of its
  own. The `._LINE` output of the break and of the outer for stays as it
  was (ag41_a, ag41_e; ObrCmd's CMD_READ). NOASMDBRK: in a file with any
  asm text, a default's number is taken all the same (ag41_p, ag41_q).
- NOFBLABN: a function made again at -O 0, or taken apart, takes as many
  labels as the usual way would have (ag41_u, ag41_r; SDOmGR in sdo.c,
  so that the functions after it come out right).
- NOSWNDB, NOSWDFB: a switch followed by a break. Its nodef label and
  its L_69998 break label are placeholders only when the body has no
  break, or when it has a default and ends in a break (ag41_w, ag41_y,
  ag41_z, ag41_zb).
- NOLITJBRA: a dead if's end joins a label reached only by a BRA
  (ag41_c3, ag41_c4). NOUCMPL: an unsigned test against 0 folded to a
  known value, whose arm is a bare break, is not gone (ag41_c2, ag41_v;
  demo main).
- NOLCONTPH: in the late pass a continue's label is numbered after the
  body (not in a do loop) (ag41_ct 0-6, ag41_ar; arp_find).
- NOLITRUN: a run of gone dead ifs, with only line records between them,
  takes no labels (ag41_ud, ag41_uf; udp_init). Only at -O 3: gold does
  it at -O 4 too (ag41_ud 0, 4, ag41_uf 0), but there it made tcp.c and
  ip.c worse, because the block-full counts are off at -O 4.
- NOSWLNE: a case arm that does not fall through, directly in a switch,
  is skipped like thl_ne (ag41_pp, ag41_pq; pop3c_eventlistener).
- NOESWPRE: an if with an empty switch (swskip, three or more labels) in
  its arms numbers k-2 of them before the if (ag41_ns, ag41_nu;
  NSCDataStore).
- NOBLKKEEP, NOBLKPOS: the old NOBLKLATE subtraction is now off at -O 3.
  Block-full numbers are taken off only for the late functions after the
  block's own function, and a late function's own blocks count from that
  function on (ext tcp_getsocket, tcp_mapsocket, bootpc_run). At -O 4
  and -K SPEED it still works the old way. Not settled: the gold probes
  ag41_bl 0-3 and ag41_bm 0-3 (a block filled in the middle of a plain
  function between two late ones) want no subtraction at all; they are
  all right with NOBLKPOS=1 and 2 of 8 without it, so NOBLKPOS fits the
  ext files, not the mechanism. ag41_bn 0, 2: a block that fills on the
  last statement but one takes no label in gold; we take one.
No new temporary kind, so no NOINNERDEF entry.
Open: an inline function with a loop at -O 3 (ag41_pv, ag41_pu; likely
PakUart AddDataToSend0 and pul main); a do loop with continue or break
in the late pass (ag41_cd, ag41_ct 7); `while (g) { .. break; }` in the
first pass (ag41_y 0, ag41_pq 2); if (0) in a case (ag41_c2 1, 4, 5);
an empty switch with no default or in a loop (ag41_ns 1, 9); appLED (1
short), pop3c_parsestat. Uart putdec and OstatokDiv10 differ in
unrolling; NDD22 is the allocator's. At -O 4 the block-full counts are
off in tcp.c (gold takes one in process_tcp_out) and ip.c (gold takes
none in ip_check_cs, -O 3 does), so tcp_mapsocket is 2 labels high.
## A named byte and a named word at the top of the order (2026-12-31, agent 46)

Probes pa46 (ag46_a-j; pa43 ag43_t-z re-run; rt/ag46_rt.c). Agent 43's
"word before a non-index byte" lost 7 corpus functions because the word
there was not second: gold's rule is about the first two only.
- NOTOPBW (opt.rs allocate_w0, after every reordering, just before the
  registers are given): when the first two locals to get registers (longs
  and far pointers counted) are a named byte (or a byte parameter's
  stand-in) and then a named word, pointer or stand-in it meets, in a
  function with calls, the word goes first, RW0 (ag46_a a3, a4, a6, a7,
  ag46_b b1, b3, b8-b14, ag46_c c1, c2, c4, c10, c11; dns_eventlistener's
  tmp_int RW0, tmp_byte RW1). Two bytes on top keep the word behind them
  (ag43_z v2-v4, ag46_a a1, a8: the corpus functions, several bytes, the
  word last); a kept address on top, no swap (ag46_c c3).
- Not when: the word is second only through a rule over a heavier named
  local (misc.c key2_send; stand-ins left out of that test, ag43_k k2);
  a scaled index made from the byte takes its register where the byte
  dies (ag46_h h1, misc.c tmo_check; one live beside it swaps, ag46_g g9);
  the word is made from the byte or the byte from the word (ag46_i i1-i4,
  util.c putBIN_int; canOpenDriver.c receiveMsgHandler_); the word is a
  byte call's value widened, no loop in the function (gold makes no
  variable of it, `A, 0`: ag43_v v2, ag46_e e2, e3, e5); the byte is passed
  widened to a call in a loop that does not set it (gold makes the word
  once ahead of the loop and that comes first: ag46_e e10, ag46_f f6, f8);
  both are parameters' stand-ins (ag46_j j2 at -O 3, bootloader.c
  puts_count); a leaf function (tuner.c tuner_pi_stored).
- DBGORD now prints FUNCORD lines (the function), FINALORD (the order the
  registers are given in) and TOPBW (a swap).
- Ext exact, base → new: O0 846 → 846, O1 623 → 626, O3 572 → 575, O4
  529 → 532, -K SIZE 593 → 596, -K SPEED 529 → 532 (arp_send_req,
  InitTransmission, NE2000WriteEthernetHeader at every level), none lost,
  no diff count higher. arp_add 96 → 32, dns_eventlistener O1 132 → 38
  (O3 196 → 98, -K SIZE 137 → 45), Slugebn tem 38 → 4, receive_line
  (-O 3 and up, -K SIZE), f_can_send (-O 4, -K SIZE, -K SPEED) better.
- Left: arp_add now has q RW0, i/j RW1 as gold, but the stand-in for its
  hardware-address pointer still goes first on the retry made for the
  `.csgm` long (the first try has the long parameter's stand-in on top),
  so it misses RW2 and `.csgm` RL0. canRcvHardMB90591 is not this rule
  (two `.csb` on top; gold copies the byte parameter into RW2 and has RW0
  for the scaled index then pM, ours leaves RW0 unused). ag43_v v1 (both
  `A, 0`), ag46_f f1 (gold's hoisted widened byte in RW0) and the leaf
  case ag46_b b9 (ours puts the word in RW4) not reached.
Checks: corpus 4x 1659/1659, r955 1734/1734, r967 1875/1875, modgate no
LOST, rt/ag46_rt.c 24/24, mg 640/640, mgd 800/800, localgen + narrowgen
49001-49060 960/960, longgen 54700-54759 960/960, vgen 49101-49200
1188/1200: the 12 are v49168 f26 in every model and level, the same code
before this work, and right for a 16-bit int (the generator's
`(tb[a] + tb[b]) | 1` overflows 16 bits in the gcc reference: 65568 there,
32 here); a vgen fault, not the compiler's.

## -O 1 kept rows across ifs, known statics, a static array's address from a loop's test (2026-12-31, agent 45)

Probes pa45 ag45_a-s; run time rt/ag45_rt.c. All -O 1, -O 3 and -K SIZE.
- NOCSBRUNIF (opt.rs cse_block, run_if): an if with no jump, label or
  loop in it (no else or an else) is one of a run: the row kept across
  it, its test and arms read through it, none writing the index (gold
  keeps `i*16` over a loop body across `if (soch < 0) rs();`, ag45_a f1,
  pa39 ag39_d f1). NOWINFLOOP: an arm ending in `while (1);` (the
  RESET_SYSTEM macro) is such an if too (ag45_l).
- NOCTINF (codegen.rs): a loop body's last if whose arm ends in a loop
  that never ends: its own false label is the step's label (the
  placeholder's number still taken), and the body counts as not ending
  in an open if, so the step's markers follow (ag45_m f1, f2, ag45_n f6,
  ag45_o f2). Ext http_server.c https_init exact at -O 1 and -K SIZE (74
  and 81 lines before), -O 3 85 -> 10.
- NOCSESPAN (codegen.rs, opt.rs cse_spans): a never-written index's
  `.cse` whose reads span a branch (in the smallest statement list holding
  them, a statement between the first and last that is not a plain
  expression): every store through it at `@RWn+sym`, none by MOVEA first,
  the last not changed in place, even those before the branch (ag45_b
  p5-p9, p12, ag45_d q4-q6, q10-q12, ag45_g t6-t15); all in one block,
  MOVEA as before (ag45_f s1, s2, ag45_g t1, t10, ag45_d q1-q3, q8).
- NOSTATPTRK (gconst_prop): a static whose address is taken nowhere in
  the file keeps its known value past a store through a pointer (ag45_e
  r4, r11, ag45_h k4, k6); an external one (k1, k5, k7) or one whose
  address is taken (k2) is forgotten as before; calls still forget all
  (r3, r10). NOGTESTFOLD: an if's test (no else) made of constants by the
  known values folded, so the if goes or becomes its arm (ag44_g g7,
  ag45_e r1, r2, r5, r14); with an else, or a switch, only the constants'
  widening (corpus climate.c pnl_init needs known_conds' own dropping).
  NOGKFOLD: a statement reading a known value has its constant operations
  folded, `n = 4; gv = n + 1` stores 5 (ag45_e r9, ag45_i m1, m2, m4, m5;
  m3 `n * 3 + gi`: gold loads gi first, open).
- NOJIFLEAVE (cse_block, leave_if): in a loop, an if whose block arm of
  plain call-free statements ends in a continue (`{ k++; continue; }`)
  is a jump if of the run, its test read through the row, the uses after
  it by MOVEA (IFL_T) and the last not changed in place (ag45_p w1, w2).
  NOCSBSTAT: a static index never address-taken keyed as a local but
  killed by calls (ag45_p w1, ag45_q w5, w7, w9; w4 across a call: made
  again); NOCSBGVAR: an external index too, killed also by any store
  through a pointer or into an array (ag45_q w6; w8 not); both only in a
  run and read in more than one statement (corpus af.c af_demote_freq at
  -K SIZE). Ext https_run 66 -> 53 at -O 1 and -K SIZE, 100 -> 87 at -O 3;
  what is left is register choice (gold the row in RW1, the counter RW2).
- NOACWHILE (ac_region): a static array's address first met in a while's
  or a for's test, made whatever passes: set there each trip, read by the
  body, not by what follows the loop (ag44_c c9, ag45_s v1, v3, v5; v2:
  after the loop, not kept). Not a do-while (v4) nor the right of && (v6).
- NOACDET: cse_addrval's arrays in declaration order, not by address:
  ext dio.c main was 28 or 32 lines from run to run (master too).
Ext exact before/after: O1 617 -> 618, O3 551 -> 551, -K SIZE 587 ->
588, O0 846, O4 521, -K SPEED 521 unchanged; only https_init and
https_run changed; nothing lost, no function worse. Corpus 4x 1659/1659,
r955 1734/1734, r967 1875/1875; modgate no LOST.
Left: bootpc_run (gold propagates `i = 0; a[8 + i++] = ..` constants;
ours only `a[i++]`, ag45_j b2, ag45_k c1; and gold enters `for (; i < 40;
i++)` past its test when i is known, c2-c4); sbrk (gold keeps `brk_siz +
size` for a static from the if's two tests, makes `brk_siz += size` a
store of it and reads it again for `brk_siz`); w3 (gold drops a
parameter's `k++` before a return); the `.cse`/`.csb` registers against
locals (ag45_p w2, ag45_q w5).

- Wrong code, every level (an old one, found by narrowgen n21715 in SMALL
  and MEDIUM): `m = *pu = (int)a` with `a` a signed byte and `*pu` an
  unsigned byte loaded `a` with MOVX, so the assignment's value (the
  unsigned byte, widened with ZEXTW) kept the sign's high byte. Gold folds a
  byte widened to a word and stored to a byte: `*pu = (int)a` is `*pu = a`,
  read with MOV (gold probe zz_m1 f, g at -O 0, equal to ours now). The
  parser reads the byte as the stored type under that widening in a plain
  byte assignment, `(int)(UC)a` (NOBWBFOLD); the word itself is kept, as gold
  keeps it in RW0 (r955 kernel `t = kind = (int)unit_variant`: dropping the
  widening lost that function).

## Agent 47: -O 3, -O 4 and -K SPEED label numbering (pa47)

- NOBLKNONE: at -O 3 the first pass's block-full labels are never taken
  off for the late pass (all 8 of ag41_bl 0-3 and ag41_bm 0-3, ext ip.c
  ip_check_cs). NOBLKPOS no longer acts at -O 3.
- NOBLKO4: block-full estimates now also run at -O 4 and -K SPEED (every
  function, not only late ones), and a read or store through a pointer
  is one node fewer there. With it NOBLKNONE holds at -O 4 too, and
  NORUNO4 turns NOLITRUN's single label for a run of gone literal tests
  on at -O 4. Gold probes pa47 b4 ag47_o4bl 0-2, ag47_o4bm_0,
  ag47_o4bk_2, ag47_bf 1-3; ext tcp_newstate, tcp_sendcontrol,
  tcp_sendreset and udp_init now exact at -O 4 and -K SPEED.
- NONDLAW: a switch with no default whose last statement is a loop with
  no test, or a test always true, and no break, numbers its unused
  no-default label like one that ends in break or return (ag47_w3, w9,
  w10, w13, w15-w19, w23; not inside a loop, ag47_w11). Fixes ext
  tcp_mapsocket (process_tcp_in's RESET_SYSTEM()).
- NODOAWE: `do ; while (1);` nested in an if, switch or loop makes its
  function late (ag47_d4, d9, d10, w15; not at the top of the function).
- NODWAEND, NOLDWLINE: a late-pass do loop with a test always true that
  is last in an if's arm numbers its end like NODOW1END's and has no
  ._LINE for the while (ag47_d4-d6, d9, d10; not at the top, ag14_w 2,
  5; not when left by return or break, ag14_ac 1, 4, ag14_z 2).
- NOINLFLOOP, NOINLLPX, NOINLDOL: loops inside inline copies are not
  counted in the first pass's "a label fewer per loop"; a late copy with
  a loop places its exit label only when a branch uses it; a copy with a
  loop makes the function late (ag41_pv 0, 1, 2, 4, ag41_pu 0, 2, 5,
  ag47_i5, j1, j4, j5, k2).
- NOUNREFST: at -O 1 and above an unreferenced static function is not
  emitted (its labels are still counted); self-reference counts as a
  reference (ag47_s1, s2, i7; -O 0 keeps it, ag47_s1o). Ext dio.c main
  at -O 1 closer.
Node calibration (gold -O 1 nodes per statement, pa47 nb/thr.py): j=K 2;
nb[j]=K 3; nw[j]=K 3; nb[10+j] 3; ns[j].a=K 4; ns[j].b=K 5; j=i++ 5;
nb[i++]=K 5; nb[10+i++]=K 6; *bp++=K 6; sp->b=K 3; nb[j]=nb[k] 5;
k=nb[i++] 7; k=fn(j,K) 4 (ours 6); k=fn(j,i++) 7 (ours 8). nodes_est
was left alone at -O 1 and -O 3.
No new temporary kind, so no NOINNERDEF entry.
Open: loop last in an inline copy (ag47_j2, j3: gold exit a label
later); a do loop in a copy (ag41_pv_2 now code-only); two copies
(ag47_i2); a non-static inline function also emitted (ag41_pv_3,
ag41_pu_4, ag47_i3; PakUart CRC, AddDataToSend0); `while (!(a && b))`
on volatile reads at -O 3 is 1-2 labels short in the first pass (ag47_r1-
r6, r8, r15; -O 1 right, plain globals right: r7, r13), likely what
leaves pul debug and main off; ag41_bn 0, 2 and bootpc_run (estimate);
tcp_check_cs and ip_checksum_buf (CSE labels). Items 2-6 of agent 41's
list untouched.
## -O 3 unrolled counted loops: factor two, pointer steps, inlined bounds (2026-12-31, agent 49)

Gold probes in mg/pa49 (ag49_a-j); run-time tests pa49/rt/ag49_rta-d.c
(all four models, six levels, against gcc).
- NOCSBSTALE (wrong code, -O 3 and up): the NOCSBLD4TWICE record of a
  kept scaled index whose symbol was added in place is keyed by line, and
  an unrolled loop's copies share their statement's line: in `for (i = 0;
  i < 21; i++) { a[i + 1] = b[i]; f(); }` the second and later copies set
  the index again and read b[i] at the bare index. Now a set of the
  index drops its record (ag49_j j2, j4; ag49_h kb14). Present before for
  any constant count unrolled with a call and a store at `i + k`.
- NOUNRK2: a constant count, even, of no divisor 3, 4 or 5, is unrolled
  by two (14, 22, 26, 34, 38, 46, 58, 62; ag49_a n5-n64). The rest as
  before: 5, then 4, else 3 with copies left over.
- NOREMIN: the one copy left over steps the counter only when it is read
  after the loop; a read on the loop's last line now counts only if it
  is outside the loop (`for (..) g[i] = h[i];` on one line, or the body
  on the last line: no step, ag49_b b1, b4, b6, b7; b3 read after it).
- NOUNRINP: a counted for whose bound is an inlined copy's parameter
  (`.inp`) is unrolled as the caller's own (ag49_c c1, c2; ext PakUart.c
  CreateAndSend_Pkt_UART0 198 -> 155 lines at -O 3). What is left is the
  allocator's (gold reads the parameter's slot, not a register copy).
- NOUNRKPINC: in a constant-count unrolled loop, pointers stepped by
  `p++` once in the body are read at p + j in the copies and stepped once
  after them, after a folded index's step (ag49_d d1-d3, ag49_e e1-e8,
  ag49_f f4; ext bootloader.c CopyLoaderToRam 76 -> 6 at -O 3). One copy
  left over is made so too, unstepped, only when no such pointer is read
  after the loop and the loop is in no other (f1-f3, a pointer read
  after: as before). A parameter or its stand-in, not in var_lines, is
  judged by its last mention's line.
No new temporary kind, so no NOINNERDEF entry.
Ext exact counts unchanged at every level (O0 846, O1 627, O3 575, O4
532, -K SIZE 597, -K SPEED 532 of 846/780/780/764/780/764); only
CopyLoaderToRam and CreateAndSend_Pkt_UART0 changed (O4 and -K SPEED
76 -> 10, 203 -> 160), no function worse.
Open (from the -O 3 survey of the ext functions exact at -O 1, 45 now):
almost all first hunks are register or frame choice; the loop ones left:
- putdec (uart.c): gold unrolls `for (i = len; i > 0; i--)` with i read
  in the body (`buf[i - 1]`) by eight as a while, count in a frame word,
  copies at i - j; not made here.
- the `.uc` counter takes a lower register than a pointer or the
  counter (ag49_e e3, e5, ag49_f f4, ag49_g g3) and `.g` addresses kept
  across five copies (ag49_a n10): the allocator's.
- a full unroll (count up to 5) does not fold `*p++` into displacements
  (ag49_g g4); an unbraced body's per-copy closing marks go to the end
  when the copies read `.g` registers (ag49_a n5).
- gold sinks a constant pointer's set past other statements to the loop
  (CopyLoaderToRam's last 6 lines); `*p++ = k` in a plain loop is a store
  then an add in gold (ag49_g g7).
- Compile stop (miscgen m20073 f1, SMALL and MEDIUM at -O 1, -O 3, -O 4,
  -K SPEED, MEDIUM -K SIZE too; in master as well): `tab[t & 3].f.a =
  isum(2, tab[t & 3].x, isum(2, u, tab[t & 3].x))`. The first pass gave
  the field's address and its other bits the same register (RW7) in the
  allocator, refused (NOALLOCCHK); the retries made f1 as at -O 0, where
  NOBFT4 puts the value at rt 4, so the outer call's kept argument went
  into RW4, written and unread over the inner call: check_rl2 refused it
  as pending, though hold_over moves such a word to RW7 in the finished
  code. A kept argument in RW4 or RW5 with a calling argument after it is
  no longer counted pending (NOARGHELD); over_call still refuses one that
  hold_over could not move (probe pa50 ag50_i, ag50_k; ag50_i's gold at
  -O 3 is quite another shape, the index kept in RW6, the base in RW7).
- Wrong code at -O 1 up (an old one, found by pa50's runtime generator,
  rt/r27 g1; seen wrong in SMALL and MEDIUM, w3 ran right in COMPACT
  and LARGE): a kept argument read through an element's
  address (`f3(p->y, tab[s % 4].y, isum(1, ..))`) whose address took the
  register below the planned one was left there (RW2) and the planned
  register (RW4, holding the index) pushed. Copied to the planned one as
  NOARGRT does for computed values (NOMEMARGRT; gold -O 1 runs right).
- Not ours: a static function pointer called in COMPACT and LARGE is
  `CALL @ADB:LI_n` in gold too, which the assembler rejects (E4535A).
## Rows kept in one arm, stepped pointer stand-ins, value-first stores, and a long's zero test (2026-12-31, agent 48)
Probes in pa48 (ag48_a-ag48_r, rt/ag48_rt.c), flags:
- NOLLDFLAGS (wrong code fixed, it was in the base too): `if (g == p) { if
  (g != 0) ... }`, g a long kept in RL0. The reload `MOVL A, RL0` was
  dropped after `MOVL RL0, A; CMPL A, ..; BNE` because A still held the
  value, so the BEQ that followed tested the compare's Z and the inner if
  was never taken. The reload is now kept when the next instruction is a
  conditional branch (ag48_o o1, arp.c arp_add, arp_alloc).
- NOXIFCSB, NOXIFSHR: a `.csb` made in one arm of an if and not in a loop
  goes first (it is not ordered as an else-made one), and it does not
  interfere with every local (ag48_b f1, ag48_c g2, g3; canRcvHardMB90591).
- NOROWOFF: a scaled row temporary whose every read is `&sym + t + c`
  with the same c is set as `var*k + c` (ag48_f h1-h6).
- NOPSROWW: a parameter's stand-in that a depth-0 `.csb` read n times is
  made from is weighted n-1 more.
- NOVOLELO1: an element at a computed address given a volatile element
  at a computed address: the value first, in the next low temporary (or
  RW4), then the address (ag48_k m1, ag48_l m6, m10, m11).
- NOPINCFIRST: the same for a byte `*p++`, p a register pointer, when RW0
  and RW1 both hold locals: read, `MOVW RW4, A`, then the step (ag48_p p1,
  p5; ag43_l l4; arp_add `q->hw[j] = *hw++`).
- NOPSINC1: a pointer stand-in stepped by `p++` where it is read, in a
  loop node with no call, counts once there instead of as a read and a set.
  This applies only when a named non-parameter local counter is tested in
  a loop, the stand-in is live across a call, and the pointer is not the
  target of a `*p++ =` store. Each limit has its own probe: ag48_n, ag43_k,
  ag43_l, ag48_r w1 / iic.c iic_write_pll, ip.c ip_checksum_buf at -O 3,
  system.c atoi, bootloader.c puts_count, variahw.c hex_convert.
- NOPXSTEP: the PX rule (a stand-in across a call before a local not
  across one) is skipped for a stepped pointer stand-in against a
  loop-tested counter, unless the stand-in is live across a call inside a
  loop (ag48_n r1-r8, ag48_q q1-q3, bootloader.c SendCanBuf).
- Ext exact, base to new: O0 846 to 846, O1 626 to 628, O3 575 to 577,
  O4 532 to 534, -K SIZE 596 to 598, -K SPEED 532 to 534. arp_add and
  arp_alloc are now exact at every level, none lost, no diff count higher.
  canRcvHardMB90591 186/220/204/196 to 32/54/46/46 (O1/O3/O4/KSIZE),
  SendCanBuf(_R) 51 to 41 at O1 (also lower at the other levels), and
  f_can_receive down by 2. dio.c _main shows 28 or 32 from run to run,
  the base binary too (non-determinism that was already there).
- Left: canRcvHard's bitfield unit read through a row at byte offset 1
  (gold `MOVEA RWt, @RW0+_cm0; MOV A, @RWt+1`, ours `.csb` in RW6 by the
  DTB form). Word `d[j] = *s++` (ag48_p p4) and ag48_q's
  buf/i/len order (gold buf, i, len) are also open. Not reached: ag43_v v1,
  ag46_f f1, ag46_b b9.
Checks: corpus 4x 1659/1659, r955 1734/1734, r967 1875/1875, modgate no
LOST (same as base), rt/ag48_rt.c 24/24, mg 640/640, mgd 800/800, localgen
and arrgen 51001-51060 960/960, longgen 54900-54959 960/960, vgen
(pa48/vgen.py, 16-bit safe) 51101-51200 1200/1200.

- NOARGHELD (agent 50) is OFF by default (on only with ARGHELD=1): treating a
  kept RW4/RW5 argument as not pending over a later argument's call gave wrong
  code in csh17 (agent 28's runtime test) in SMALL and MEDIUM at every level,
  -O 0 included: the function had been refused and made by the simple pass,
  correctly; with the rule it passed and the held word was not moved
  (hold_over does not cover that case). miscgen m20073 stops again at -O 1 up
  in SMALL/MEDIUM (a refusal, not wrong code); the real fix is still open.
  NOMEMARGRT (the pushed-register wrong code) stays on.

- NOROWOFF (agent 48's fold_row_off) is OFF by default (on only with
  ROWOFF=1): wrong code in cg c163 f5 (MEDIUM -O 1): `for (; k < 8; k++)
  ti[i] = r * 2; .. ti[i + 2] = tb[i];` folded the +4 into the `.csb` row
  temporary although the loop's store reads it with no offset; the scan did
  not see that read. Open: find which form the scan misses.

## fold_row_off wrong code fixed, NOROWOFF back on by default (2026-12-31, agent 48)
Case: cg c163 f5 at MEDIUM -O 1, `for (; k < 8; k++) ti[i] = r * 2; ...
ti[i + 2] = tb[i];`. The fold ran straight after cse_scaled. Afterwards
lh_cse_merge merged the loop's hoisted `.lh = i*2` with the `.cse`, giving
`.lh = (.cse = i*2 + 4)`, so the loop's store went to ti[i+2]. Fixes:
- the fold now runs once, after lh_cse_split, on the temporaries from
  cse_scaled and cse_block together;
- a set of t counts only as a statement (one in a for's first or third
  part counts too). A set whose value is used refuses: `x = (t = ..)`, a
  test or a return;
- every mention of t is counted, and the fold refuses unless that count
  equals sets + reads.
Probes: rt/ag48_rt.c gains c5 (the c163 shape) and c6. The fold's probe
gains still hold (ag48_f h2-h4, ag48_h v1, canRcvHardMB90591 52 to 32 at
-O 1 against NOROWOFF).
Checks with the rule on: ext no function lost at any level, and only
canRcvHardMB90591 changed (O1 52 to 32, O3 74 to 54, O4, -K SIZE and -K
SPEED 66 to 46). Corpus 4x 1659/1659, r955 1734/1734, r967 1875/1875,
modgate no LOST. rt 24/24, cg 2412/2412, mg 640/640, mgd 800/800,
localgen and arrgen 51001-51060 960/960, arrgen and structgen 59001-59200
4800/4800, longgen 54900-54959 960/960, vgen 51101-51200 1200/1200.
## Retries made repeatable: state carried from one run of a file into the next (2026-12-31, agent 53)
A function refused is made again in a later run of the whole file (held
arguments, then as at -O 0, then the simple pass). Each run read what the
run before had left, so a retried function was not made as a fresh build
in that state would make it (pa50 ag50_i f0 at -O 3, SMALL and MEDIUM, with
ARGHELD=1: pass 3 kept `RW2` between A and RW7, pass 4 and a fresh plain
build did not). Fixed, each behind its own flag:
- NOVARRESET: each run starts from the variables as parsed (main.rs
  all_vars, restored before every generate). Frame offsets (and inits the
  passes rewrite through the shared declarations) were left by the run
  before.
- NOBUMPCLR: NOBUMPREST's marks (BUMP_FROM) cleared at each attempt
  (func_once). One left over sent the next attempt's work register back to
  RW2. This was the ag50_i f0 difference.
- NODBGIDCLR: the debug tag numbers (Tag.dbg) reset each run. A tag
  numbered in the run before gave no `._MEMBER` definition in the next, so
  a file that needed a retry lost local struct definitions in its -g
  output (ext FSMv2 appLED.c at LARGE -K SIZE; corpus iic.c, u6a.c, u6b.c
  when made twice).
- NOGENCLR: never-cleared marks reset at the start of generate():
  BUMP_FROM, UBCALLS, LANDWB, STATIC_LABS, IO_SYMS, INL_SPANS,
  LATEOR_ROOT, LATEAND_ROOT, DEAD_DECL, VANISHED, GONE, NEXT_FOR, the
  freassoc groups (HGROUPS, FLEAVES, HOISTED, SWAPS), simple INITS,
  EMPTY_LINES, BRK_LINES, UCMP0, SINKSUB_LINES, SW_HEAD and G_REGKEYS.
- NOFILECLR: with several files on one command line, FB_LABN, SCLOOP_OFF
  and REF_COUNT are cleared before each file.
FB_LABN (the label count of a function's usual attempt, kept on purpose)
is still carried from run to run. All of these clear state that is empty
when the first run starts, so first-run output cannot change. Checked by
byte-diff against the base for every ext file at O0, O1, O3, O4, KSIZE and
KSPEED and for the corpus (r1001 at default, O1, O3, KSIZE and O4; r955;
r967): identical apart from __TIME__.
Debug aids: DBGRETRY makes every run twice and reports a function whose
code differs between the two, or between two runs that made it the same
way (labels renumbered per function). DBGRETRY=dir also writes each run's
output. DBGRETRYV lists every function's mode per pass. DBGRETRYSET=
`hold;plain;simple;scloop` starts a fresh build in a given retry state.
DBGRETRYAST hashes, and DBGRETRYAST=dir also writes, the tree before each
run; deep expressions can overflow the stack.
Sweep (ext + r1001/r955/r967 + miscgen 58001-58300 at -O 1, -O 3,
-K SIZE, -O 4 in SMALL, MEDIUM and LARGE): 184 reports without the
fixes (mg 40 in 6 programs, r1001/r955/r967 48 each in iic.c, u6a.c and
u6b.c), 0 with them. The only stop, in both, is ext MB96F330 dma.c in
LARGE: `MOV R0, #15 overwrites a pending RW4/RW5`. Retries that changed
(m58141 f1 and f2, m58175 f4, m58209 f3, m58288 f3, and appLED's debug
head) now equal a fresh build in the final retry state, labels apart. All
300 miscgen programs run right in 3600 builds.
Open: per-attempt state inside func_m's own retries (EVICT, the
Decl-init edits made by an attempt, the level >= 1 gate that skips
func_once's per-function clears for -O 0 and plain functions) is
untouched, and DBGRETRY does not see it. ORIG, COPIES and NVAR (inlbody)
still cross files.
## Compile time: long blocks and long functions (2026-12-31, agent 52)

Agent 49's run-time test with ~200 statements in main took minutes. Made
again in mg/pa52 (gen.py: ag49_rt.c with main as N straight-line test
blocks, 9 statements each; gen2.py: N mixed statements with locals, ifs
and loops) and timed on the build host, one at a time, CPU seconds:

    file (stmts)          level        before   after
    m160 (1440)  SMALL    -O 0         17.1     0.08
    m160         SMALL    -O 3         27.9     1.6
    m160         LARGE    -O 3         68.7     1.7
    m160         LARGE    -K SPEED     82.3     2.2
    g800 (800)   SMALL    -O 3         11.1     0.74
    g800         SMALL    -K SPEED     13.1     0.73
    g3200 (3200) SMALL    -O 3        >300      8.7

(-O 0 grew as n^3: m20 0.12 s, m40 0.37, m80 1.7, m160 13-17.) Every
level was slow; found by sampling stacks (eu-stack) on the host. All
pure speed-ups, no output byte changed, no new flag:
- codegen block loops: prev_far_of (the run of expression statements
  before each statement, each with defs_before at it) was cubic in the
  block's length, defs_before and kdefs_before per statement quadratic,
  with an env::var per element. Now BlockCache, built once per block:
  defs_before / kdefs_before as reversed slices of one list, prev_far's
  entries shared (Rc). defs_one / kdefs_one are the old loop bodies; the
  flags they test are read once (env_on!).
- opt::flow liveness: HashSet per node per pass; now bit rows over the
  variables read anywhere, same order, same fixed point, turned into the
  same HashSets at the end (main of 2880 nodes: 150 ms to a few ms per
  call, about 50 calls). Undone: it made output vary from run to run,
  see the next entry.
- set_banks rl_live / rw_live: a forward scan to the end per line; now
  one backward sweep per register, kept.
- allocate_w0's ordering (an insertion sort, so quadratic comparisons):
  per-variable predicates asked again by every comparison are kept
  (memo_b): fa, psacr, thr, the variable's part of px, joinv, topuse,
  topnd, post_test_only, switch_reads_of; gmax once; st_only's counts and
  top_reads_nd for all variables by one walk each.
- cross_jump_x: each label's jumps found by a scan of the whole body (and
  a format! per line) per label per round; now one index per round.
- finalize_regs ldl: last read and back jump per word kept.
- bankchk St::equal compares the fields instead of building both places
  maps.
Proof: every ext file at all six levels, the corpus (r1001 four
variants), r955, r967 and the mod files at all six levels compared byte
for byte before and after (1488 files; only __DATE__/__TIME__ strings
differ), plus the pa52 probes at six levels in SMALL and LARGE (72
identical). Ext at -O 3, CPU total: 18.7 s before, 16.1 s after.
Left: -O 3 on g3200/g6400 still grows about n^1.6 (allocate_w0's
comparisons, bankchk alloc's joins building BTreeMaps of string keys,
cond_temps); nothing cubic seen.

## Output varying from run to run: a stale pointer key (2026-12-31, agent 52)

After the entry above, ext pop3_client.c at -K SIZE gave `"event", P, 1,
A, 8` for the parameter instead of `R, "RW2"` in about 1 compile in 100;
the binary before it, never in 400. Cause: CTW (opt.rs, the loop counters
widened in place, put low) is a set of variable addresses, filled in
optimize() and cleared only at the next call. A temporary it names can be
dropped and its memory given to a later variable, which then counts as
one: in pop3c_eventlistener a kept global address (`.g`) did, was put
first in the order, and the parameter lost RW2. Which address is reused
depends on the order of earlier frees, and that on hash-set iteration
orders (random per run); the bit-row liveness changed the heap's pattern
enough to make the hit happen in some runs. Fix: liveness back to the
HashSet loop (the other speed-ups kept): 1000 compiles of the file all
RW2.
- Not fixed: keeping CTW's variables alive (so that no address is reused)
  changes ext output at -O 1 to -K SPEED (udp.c, tcp.c, pdo.c, Slugebn.c,
  Terminal.c, global.c and others; at -K SIZE 3 more functions right
  against gold, udp_getfreeport's labels moved): the matches today rely in
  part on reused addresses hitting by chance, the same way in every run.
  Worth a task of its own (with the other pointer-keyed sets that are not
  cleared per function).
- tools/detext.py: every ext file at all six levels compiled N times
  (default 20) plus pop3_client at -K SIZE 300 times; any output that
  varies is listed (__DATE__/__TIME__ masked: NDD21.c and NDD22.c print
  them, which looks like variation). The gate's det.sh compiles only the
  corpus four times, and missed this. It finds the old binary's flip;
  with the fix: 1025 file-levels, all the same every time.
- Proof: b11f521 with the fix against 10437ba, and this tree against its
  parent, every ext/r955/r967/mod output at all levels byte-identical
  (1348 each). -O 3 on m160 SMALL 2.2 s with the bit rows, 3.3 s without
  (27.9 s before the entry above).

## Agent 51: -O 3, -O 4 and -K SPEED label numbering, continued (pa51)
Probes in pa51 (ag51_*), gold from probes only. All behind flags:
- NODEMORG (opt.rs), NODMCOUNT: at -O 3 and -O 4 a loop's test
  `!(a && b)` is rewritten by De Morgan to `!a || !b`, as gold numbers it;
  count_loops and the first pass's mix count see through `!` (ag47_r1-r6,
  r8, r15; ag51_a*).
- NOVOLNOTL, NOVOLNOTO, NOVOLNOTS, NOVCMPSP, NOCHVOWE: a volatile read
  under `!`, or compared with a constant, owes its label like a plain
  volatile operand; a chain as the second operand owes by its first leaf.
- NOMIXVOL, NOMIXSPARE, NOGMIXOWE, NOMIXORX, NOVOL2LATE: the mix formula
  and the late guard and bottom tests take what the test really used
  (volatile and pointer operands); the guard's labels are renumbered
  with the unused ones first (ag51_h2, p4, ag47_r5).
- NOFORAWL2: `for (;;)` written as such, straight after code, has its
  line twice (not after a label, where it is twice already; not with a
  continue, nor when its body starts with an inline copy; ag51_p5,
  p7-p9, pb, pc, ag41_pu_3, ag47_q4, w13).
- NOINLCALLLT, NOINLCALL2, NOLPCLOSE, NOILXLAST: a late copy with a loop
  marks the call's line after the first loop's guard jump and its own
  closing line after a plain last statement; a copy right after another
  copy's closing line puts that line in place of its call line (-O 1
  too); a copy ending at a loop's or if's end label renumbers it as the
  copy's exit, after the copy's labels (not when the copy is an if's arm
  itself, ag51_k7). Fixed ag47_j1-j5, ag41_pv_0, 1, pu_5, ag47_i5,
  ag51_k2-k7; ag47_i2 is now label-only.
- NOBRKLASTLN: -O 1, a tested loop whose body ends in a break has no
  line after its test (ag51_y0, br1, br2, br5, br6).
- NOBRKONCE, NOONCELINE, NOONCEBOT: a tested loop always left by its
  last break (no continue) does not make a function late, is not counted
  in the first pass, has no line after its guard, and its unreached
  bottom test takes a label fewer (ag41_y 0, 2, ag51_br1, br2, br5,
  bl1-bl3).
allchk over every pa* probe: 221 better, 0 worse, no MISSING or DUP.
Ext unchanged at every level (O0 846, O1 627, O3 575 + 9 label-only, O4
and K SPEED 536 + 19, K SIZE 597 + 3).
No new temporary kind, so no NOINNERDEF entry.
Open: ag47_i3, ag41_pv_3, pu_4 (a non-static inline function also
emitted: its own late labels start one high); ag47_i2, i6 labels; a
copy as an if's braced arm (ag51_kk1-kk5); 3-operand volatile chains
(ag51_m22, a7, h4) and empty-body `va || ...` (x5-x8, m2, m5); a once
loop with a return in it (ag41_pq_2, ag51_bl4) or a break in an if
(ag51_br6); -O 1 for-loop step line and do-break (ag51_br3, br4, pq2);
agent 41's items: do loops with continue or break late (ag41_cd,
ct 7), `if (0)` in a case (ag41_c2: the loop's exit value is not known
after the dropped break and its labels are not counted), empty switches
(ag41_ns 1, 9), appLED and pop3c_parsestat; pul main still 1 label
short.
## A field set from a call: the call first, then the unit (2026-12-31, agent 54)
Wrong code at every level and in every model: `g.a = f()` (a bit-field,
and the call setting another field of the same unit) read the unit's other
bits before the call and stored them back after it, so the call's store
was lost. The original makes the value first and reads the unit after it
(gold probes pa54 ag54_bf2 s1-s9, ag54_c c1-c8). NOBFCALL (store_bitfield_in,
bf_call_store): the unit's address as reached (kept in a register calls
keep, else refused and made more simply), the value into the next
register, the other bits into the one after (RW5 for RW4 when R0 counts
the shift), merged and stored. As the original does: `x op call()` and
`f op= call()` keep both operands and combine them after the unit is read
(c1, c2, c8); `call() op v` reads v in the combining (c5); a whole byte
is a byte store (s9); an element's address made by `ADDW A, #sym` keeps
the index alone over the call and adds the symbol and displacement after
it (s1, near and far). A long unit's field with a call is refused and made
more simply.
This was also the real cause of agent 50's NOARGHELD case (pa50 ag50_i f0,
miscgen 20073 f1 at -O 3 MEDIUM): `tab[t & 3].f.a = isum(2, .., isum(..))`
held the other bits in RW4 over the call and was refused down to the
simple pass. With NOBFCALL, ag50_i f0 at -O 0 is exact (241 diff lines
before) and m20073 f1 goes from 637 to 43; ARGHELD changes neither now.
ARGHELD stays off. csh17's "wrong code" with it is not a held word left
unmoved: `printf(.., g1(..), g2(..), pv.state)` with g1 setting pv.state.
The original makes the calls first and reads pv.state after them, as
ARGHELD does; gcc reads it first. Softune's own build of csh17, assembled
and run with our tools, prints the same values as ours with ARGHELD
(MEDIUM and LARGE, -O 0 and -O 1). The test depends on unspecified
argument order. With ARGHELD off csh17 matches gcc; COMPACT and LARGE
make that statement in gcc's order either way, which is not the original's
order (left open).
NOBFOB5: a word field's other bits in RW4 while R0 counts the shift (R0
is RW4's low byte) were refused ("MOV R0, #15 overwrites a pending
RW4/RW5"), and so was ext MB96F330 dma.c in LARGE at every optimised
level. They now go in RW5, as the original's (gold probe ag54_d d1, exact
at -O 0 for those lines). dma.c in LARGE compiles at all six levels. Gold
for it in LARGE was made once (-O 1), with run.py's `-T p,-B`.
NOLFOB3: wrong code before, a long unit's field whose address is in RW0 or
RW1 (`tab[n & 3].l.b = tab[n & 3].l.b + 1000UL`): the other bits went to
RL0 over the address. Now RL3, the value made from RW1 (RW4 when RW1 is
used), as gold probe ag54_lb u1 does. A far address in RL0 is read through
RW1's bank, so RL0 stays whole for the store. A bank left in ADB with a
value that could change it is refused.
Runtime tests: pa54/rt (ag54_bf, ag54_bf2, ag54_bf3, ag54_lb, ag54_c17f,
the last a copy of csh17 with pv.state read first), all right at six
levels in four models, and ag54_bf3 right under Softune's own build too.
Checks: ext exact unchanged at every level (O0 846, O1 629, O3 577, O4
538, KSIZE 599, KSPEED 538; same function lists). In LARGE at O1 and O4
only dma.c changed (it compiles now). Corpus r1001 4x 1659/1659, r955
1734/1734, r967 1875/1875. Whole programs at -O 0, -O 1, -O 3, -K SIZE and
-O 4 in all four models: csh 1200/1200, cg 4020/4020, mg 1600/1600, mgd
2000/2000, miscgen 60001-60200 4000/4000, longgen 60601-60700 2000/2000;
rt 120/120 at six levels; longgen 55400-55459 960/960 at four levels.
Open: gold's other shapes for indexed and pointer fields (c3: the array's
address and the index in two registers over the call; long fields in far
data) are not made. A long unit's field set from a call is refused (made
by the simple pass).

## -O 1 dead steps, kept jumps, ?: frames, `d[j] = *s++` and stand-in order with calls (2026-12-31, agent 55)

Seven rules, each with its own off switch; gold probes are in pa55
(ag55_a, ag55_b, ag55_d, ag55_e) and pa48 ag48_p.
- NOSTEPDROP (opt.rs locals): a local's step or compound assignment
  whose value is never read again, such as `ind++; return 0xFF;`, is
  dropped like a dead plain store. Only for non-volatile integer or
  pointer locals in registers or the frame, not parameters (gold keeps
  `p++` before a return on a parameter's stand-in, ag55_e f3).
- NOBACKDEAD (opt.rs thread_jumps): an unreachable block holding only a
  jump back up, which follows a BRA to the next block and is the target
  of a conditional branch, leaves a dead marker and its ._LINE lines, so
  the BRA before it stays as gold has it (pdo.c sendPDOevent).
- NORLEMPTY (opt.rs drop_reload): a reload dropped right before a label
  marks the spot kept and dead, so the jump to that label is not
  threaded away (ag55_b b1-b5).
- NOQFR0 (codegen.rs prologue): at -O 1 and above, a frame made only of
  ?: temporaries that the body never addresses takes no room; gold
  never reserves it when the value is made in A (Slugebn.c tem).
- NOSIXPINC (codegen.rs assign_in): `d[j] = *s++` with s a register word
  pointer: the scaled index into RW4, the value into RW5, s stepped, the
  base added to RW4, then the store.
- NOPSTEPAC (opt.rs allocate_w0): at -O 1 the rule placing a stepped
  word pointer's stand-in after a plain local at equal weight also
  applies with calls, when the stand-in is not live across a call in a
  loop and the other local is a named one not live across a call. A
  byte pointer's stand-in keeps the old order (ag48_p p1, p2, p6).
- NOPXFIN (opt.rs allocate_w0, NOPXSTEP): a loop test that is the
  function's last node, with only its way out of the function, counts as
  a test, so the stand-in goes after the counter (ag55_e e2).
Gains on ext: -O 1 629 -> 632 and -K SIZE 599 -> 602 (sendPDOevent in
both MB90F591 and MB96F330, Slugebn.c tem), no losses at any level.
Runtime test: pa55/rt/ag55_rt.c, which every rule changes.
Open: `d[j] = *s++` with the index already in a register (a CSE, ag55_a
a8, a9, a17), with `+ 1` or `& 0xff` on the value (a10, a12), `*--s`
(a19) and long elements (a18). A ?: value spilled to the frame where gold
keeps a register (ag55_d g1, g8, g9). Loop-entry BRA to the test kept by
gold (d1, d3). An inner loop with a break, one label number off (tcp.c
and udp.c getfreeport, code otherwise exact; ag55_e h1, h4 show it and
more). The allocator order in ag48_q, ag43_v v1, ag46_f f1 and ag46_b b9
is untouched.

## Agent 56: once loops, do-break lines, copies' late labels (pa56)
Probes in pa56 (ag56_*), gold from probes only. All behind flags:
- NODJNAGAIN (opt.rs): a jump left by the dead code just dropped, to the
  label next, goes too; when it has no code of its own since a label no
  one jumps to, its line and those after it go with it (ag51_br4,
  ag56_d3, d4, d7).
- NOWLNOTEST: a do's closing line is not given again when its test was
  never reached (the body left by its last break) (ag56_d4, d6).
- NODOTOPLN, NODOTOPREN, NOFOREVTOPLN: a do (or `while (1)`, `for (;;)`)
  whose top no one jumps to, with nothing since a label or the
  function's start, has no line of its own; a label just before takes
  the top's number (ag56_db, dd, d4-d7, d9, de, p6).
- NORETLASTLN, NOSTEPDEADLN: -O 1, a tested loop whose body ends in a
  return has no line after its test; a step never reached (body ending
  in break or return) has no closing line before it (ag51_br3, ag56_f3,
  f5, f6).
- NOONCENEXT, NOONCEENT: -O 1, a loop straight before a loop run once
  at most is entered at its test, its exit test sent to the once loop's
  test and the jump back after it; a once loop's entry is a plain jump,
  jumps to it sent on (ag51_pq2, ag56_p1, q1, q4, q5, e3).
- NOONCEBRKN: -O 3, not late, a once loop with a break of its own
  before the last: the break's label is the exit's, after the test's
  (ag51_br6). NOONCERETN: late, a once loop with a return in it: its
  bottom test's label not numbered at all (ag41_pq_2, ag56_r1, r3, r6).
- NOINLEMITLB: a non-static inline function also emitted and copied
  somewhere: its own late labels a number lower, the later functions'
  unchanged (ag47_i3, ag41_pv_3, ag56_i4, i5; ag41_pu_4 now code-only).
- NOBRACECOPY: late, an if's arm in braces holding a copy with a loop: a
  label more at the arm's start (ag51_kk1-kk3, kk5, ag56_k2; not an arm
  that is the copy itself, ag56_k1).
- NODOCONTPH, NODOBRKPH: late, a do with a continue numbers the
  continue's label after the body and its end after that; one left by
  `if (c) break;` (no break in an if with an else, ag24_e, q, u) numbers
  its end after the body and the break's label after it (ag41_cd_0,
  cd_3, ct_7).
allchk over every pa* probe (same probe set, base binary vs this): 66
better, 0 worse, no MISSING or DUP. Ext unchanged at every level (O0
846, O1 629, O3 577 + 9 label-only, O4 and K SPEED 538 + 19, K SIZE 599
+ 3). No new temporary kind, so no NOINNERDEF entry.
Open: ag51_br3 at -O 3; not-late -O 3 once loops before more labels
(ag56_r2, r8, r9: gold numbers one more after the loop and the return's
label one later); ag47_i2 (two copies), i6; ag41_cd_1 (do with continue
and break); ag41_ns_1 (gold keeps an empty switch without a default in
an if with an else, ag56_s1; ours drops it, and with it kept our switch
code differs), ag41_ns_9 not looked at; ag56_s5 (such an if without an
else: gold drops its test too).
## Calls among the arguments in far data: the calls first, as near (2026-12-31, agent 57)
Agent 54's open item: in COMPACT and LARGE, `printf(fmt, f1(), .., f5())`
and `printf(.., g1(..), g2(..), pv.state)` made each argument in its turn,
right to left, where the original makes the arguments up to the last that
calls left to right first (each kept in a register), then pushes right to
left, the rest made at their push. Gold probes pa57 ag57_a-f, -O 0 and
-O 1 in all four models: the order is the same in every model; constants,
string and static addresses are pushed in their turn, not kept; words go
RW0, RW1, then RW7 (RW4 moved), the last call's value, kept over no call,
in RW4; a long or far pointer before a later call in RL0.
NOARGFK: the cause was the far format string, a four-byte argument, which
made the near rule (words only) give up. A far string's or static
object's address is now pushed in its turn like a near one (t1-t4, u1,
u5-u7, u10).
NOARGHL: a long or far pointer before a later argument's real call (not a
volatile read: ext flash.c WriteFlashBuff), the others constants or
static addresses, made first and kept in RL0 (u2, u3, u9 `q3(gp, f4())`,
t5 `printf("..", f6(), f4())` at -O 0); -O 1 up not a long local, which
is pushed in its turn (u9).
NOARGVPROM: a word variable promoted to int, sign kept, pushed in its turn
as the variable is (f r2 `printf("..", a, f4(), gx)` at -O 1; not r3, a
sign changed, which gold keeps).
ARGHELD is now ON (NOARGHELD turns it off): a third word kept over the
last call goes RW4, moved to RW7 by hold_over, as gold (d w4, c4, csh17's
`printf("..", f1(), f3(), f4(), f5())`). Without it such a statement was
refused and made by the simple pass, right to left. NOHELD54: RW4 so
freed, a word set in RW5 after the call and read before the moved one's
last read goes back to RW4 (w4, c4 exact).
NOSIMORD: the simple pass (last resort) made every call's arguments right
to left; now those up to the last that calls left to right, as the
original. NOSIMCONV: wrong code, found by csh15 in COMPACT/LARGE once its
main went to the simple pass (base too with SIMPLE_ALL): a ?: arm `0` set
into a far pointer temporary as `MOVN A, #0; MOVL`, the high word what A
held. Converted to the ?:'s type (MOVN; ZEXTW, as gold).
Run order checked against Softune's own build (pa54/gt): pa57 ag57_ord
(order-dependent calls, every case above) prints Softune's value at -O 0,
-O 1, -O 3, -K SIZE and -O 4 in all four models; before, all 20 differed.
The original csh17 likewise (differs from gcc on line 2 only). csh17 and
csh47 depended on argument order (Softune's build prints what ours does,
gcc reads the other way); fixed to make the calls into locals first, the
originals kept as gold probes pa57 ag57_csh17.c, ag57_csh47.c.
Open: four or more values kept over calls (d w5-w7, c5-c7; gold RW0, RW1,
RW7, RW2, RW6, then the frame, the first spilled) and longs with words
(c v1-v5, v9-v11: RL0, RL3, words in what is left) are still refused and
made by the simple pass (now in the original's order); a register
variable's own register at -O 1 (f r6) is the allocator's.
## -O 1 kept members beside longs, empty loops in files with asm, a step label after a later loop, byte steps before a loop (2026-12-31, agent 58)

Gold probes are in pa58 (ag58_a, ag58_b, ag58_c, ag58_q, ag58_o, ag58_s,
ag58_t2, ag58_v, ag58_z, ag58_n2, ag58_r2, ag58_m2, ag58_k).
- NOPMLONG (pmem2.rs, opt.rs allocate_w0): a kept member (`.pm`) is now
  made beside a long local too when the function calls nothing, and it
  takes RW4/RW5 first there (ext fifo.c fifo_pull_uint32_nocheck).
- NOPMLINE (codegen.rs): a kept member set before its statement gives no
  second line record for that statement (ag58_c c1).
- NOT4LDTWO (opt.rs finalize_regs): an RW4 local set once by a load and
  read twice, with no byte of RW4 or RL2 the code's own in between, stays
  in RW4; the code's temporary moves to RW5 (ag58_b b5).
- NOASMEMPTY (opt.rs peephole, drop_unused_labels; codegen.rs): at -O 1
  and -K SIZE, in a file with asm text anywhere, an empty loop's jump to
  its test goes, and the body's label and its lines merge into the
  test's; a bit test keeps the body's label and the lines on both sides
  of the test's dropped label; no closing line again; a for with a step
  and an empty body takes the step's label, one line before the step and
  none after (ext bootloader.c putch_).
- NOPRELOOP (codegen.rs): at -O 1 and -K SIZE, a for with a step whose
  body starts with an if and holds a later loop takes its step's label
  after the body (ext tcp.c and udp.c getfreeport).
- NOBLKBYTE (codegen.rs): at -O 1 and up, a byte local in a register that
  is stepped or worked from its own value in the loop's block, and read
  after the loop or in a loop around it, means the loop is entered at its
  test. A plain load (`d = *p`) does not count.
Gains on ext: -O 1 632 -> 637, -O 3 577 -> 579, -O 4 538 -> 540,
-K SIZE 602 -> 605, -K SPEED 538 -> 540, no losses.
Found: the near misses agent 55 listed by `._SYMBOL` (Getch2,
HighDensByteWrite, udp_close, fifo_pull_uint16, https_findfile, and also
CanSendMsg, fwait, InitCanFifoBuf, DMA_change_BAP, putbytehex, CAN2_buffer,
CAN2_SendMessage, CanSendMsg_R) are the next function's `._FPARAM`
lines. A chunk holds the next function's parameter records, so each one
is really a register allocation difference in the next function
(Send_Pkt, SendCanBuf, erase, and so on).
Open: DrawDMAStatus's duplicated line comes from Softune's limit on the
size of a straight run. A call statement seems to cost 2 plus 1 for each
variable argument, and the line is repeated once a run passes about 256
(ag58_u, ag58_w). Our block_line_128 counts statements, and even
ag58_u u1 is one statement off. A bit-test empty loop nested in another
loop in a file with asm (ag58_s s3). The allocator order for Send_Pkt
(ag58_d: gold puts the length stand-in in RW6 and the named sum low), for
a leaf's loop counter in RW5 (ag58_x x1, x2, x4, x5) and for ag48_q.

## -O 1 ext: struct parameters hoisted, far pointer members, element pointers not kept (2026-12-31, agent 59)

Ranking of the 146 ext -O 1 functions not exact on base 1af4ef8, by their
first difference (a function's chunk ends with the next one's parameter
lines, counted with the next): which locals get registers 42, which
register among locals 38, parameter registers 32 (17 with code, 15 lines
only), code with the same symbols 22 (global address placement, temporary
registers, instruction forms, control flow, argument order), frame
temporaries and spills 7, frame offsets 2, labels 2, a line 1.

NOLHVALP: a struct parameter's member read in a loop is hoisted as a
frame struct's is (pa59 ag59_a f1-f3). NOLHMADDR: `&s.body` passed to a
call no longer makes `s` escape for the hoist; clobbers() sees the address
of a member chain as a store at its offset (sendSDO in both projects).
NOFRVPW: `x += p->m` with p a far pointer in a register pair reads
`@RLn+d` in place (ag59_f). NOMIXRD: an element's member past its start
through a register pointer, near or far, read through it, not copied
(ag59_g). NORVNOTW: `x = ~x` with x in a register is NOTW in place, as NEGW
(ag59_h). NOAVGELP: a member read through a named local set once to a
global array's element (`p = &g[i]`, `g + i`, `&g[2]`) is not kept by the
avail CSE nor by cse_iftest (ag59_m m6, m7, ag59_o o2, o3, o6, ag59_p p2);
a pointer from a call, stepped, copied, to a local array or set twice is
kept still (n1, n4, n5, p3, p4, p6). NOIFKVP: a word tested through a
register pointer (`@RWn+d`) is held in A for the arm, as a global's is
(ag59_m, ag59_l w6, w7). NOPCSDEF: a call's store pointer copy (.pcs) is
not live before its statement, as .cset (RW4, not RW7; ag59_j f1);
NOPCSRR: that copy register to register (ag59_r f1), tcp_send exact at
-O 1 and -O 3.

Open: getODentry's product kept in RW2 where gold has RW4 (block-local
order); PrintTimerService's tie between two equal weights (ag59_d f1);
dead stores to an unused local struct removed by gold (ag59_b f4); a
struct parameter's element folded into MOVEA (ag59_b f1); fifo_get_free_size
inlined pointer copy; pop3c_run long kept in the frame.
## Agent 61: pointer-keyed sets and reused addresses (2026-12-31, pa61)
Follow-up to agent 52's entry (a stale CTW key). Audit of every
thread-local or long-lived set and map keyed by an address:
- By variable (opt::VKey, `Rc::as_ptr`): about 120 thread-locals in opt.rs,
  avail.rs, fcse.rs, float.rs, loopa.rs and codegen.rs (CTW, CTN, LC_DONE,
  KOPAC, BRL, LHSUB, SUNK_W, SW_FRAME, COPY_W, CSB_*, LROW_*, GLATE*,
  GW3*, FV_REFS, EMBED, DEAD_DECL, CT_TE, ...), plus Codegen's cse_last
  and inl_syms. Most are cleared only at the next optimize() or the next
  function, none when a variable is dropped, so all of them could take a
  freed temporary's address given to a later variable as a member. Fix
  for all at once: every variable is made by ast::newvar() (the 70 or so
  places that made one with `Rc::new(RefCell::new(Var ..))`), which keeps
  it in KEEPVARS until the unit ends; an address names one variable for
  the whole unit, so no variable-keyed set can hit a reused address,
  whatever its clearing (NOKEEPVARS: freed as before, for comparison).
- By expression or statement: Codegen's address-keyed fields are cleared
  per function in func_once (or pushed and popped: ta_last, loop_stk,
  outer_lvs); the thread-locals are restored by scope (PTR0Z, HI16ST,
  CT_MARKS and CONDLA around temps_of, RELINED, ARGS, LOOP_TESTS,
  CSB_LOOPS, SW_TMP cleared per switch_temps), except three cells left
  set when their call returned: LANDWB (cast), LANDWST (assign1) and
  RETBX (ret_value). They now hold their value only while that call runs
  and get the old one back after (ExScope; NOEXSCOPE).
- Found: at ecfdac4 no output depends on a reused address. tools/nofree.c,
  an LD_PRELOAD allocator that never frees (no address ever given out
  twice), gives byte-identical output with the base binary and with this
  one on every ext file at all six levels, the corpus (four variants),
  r955 and r967, and with this one on 300 generated programs (200 mixed,
  100 longgen) at six levels in four models (7200 outputs); so do five
  glibc heap settings (no tcache, no fastbins, both, tcache_count=1,
  tcache_max=16) on ext. Agent 52's change of output with CTW's variables
  kept alive does not show at this tree (it was likely seen with the
  bit-row liveness, whose heap pattern differed): no gold match rests on
  a collision here, so no rule was needed to replace one. Ext exact
  unchanged: -O 1 637, -O 3 579, -O 4 540, -K SIZE 605, -K SPEED 540.
- tools/detext.py ALLOC=1: the N compiles of each file cycle through heap
  patterns (as is, MALLOC_PERTURB_, no tcache, no fastbins, both, 64 KB
  more environment, nofree.so).
  `ALLOC=1 tools/detext.py 20` with this tree: 1025 file-levels (and
  pop3_client at -K SIZE 300 times), all the same every time.
Checks: corpus 1659/1659 in four variants, r955 1734/1734, r967
1875/1875, mod no LOST; whole programs (-O 0, 1, 3, 4, -K SIZE, four
models) csh 1340, mg 1600, mgd 2000, cg 4020, 200 mixed (67001-67200)
4000, longgen 67601-67700 2000 and 56100-56159 1200, all right.
## -O 1 stand-ins read in loops, hoisted widenings, call-kept `.ar`, tied stand-ins by size, a stand-in's pointer (2026-12-31, agent 60)

Gold probes are in pa60 (ag60_g, ag60_a, ag60_s, ag60_v, ag60_u, ag60_t,
ag60_q, ag60_cb, ag60_ps, ag60_ps2, ag60_w), along with copies of ag58_d and ag58_x.
All five rules are in opt.rs allocate_w0.
- NOSTLOOPW: at -O 1, in a function that calls, a parameter's stand-in
  (not a pointer) that is read in a loop but not set in one counts one of
  its loop reads as 3 rather than 10 (ag60_g grid, ag60_a a6, ag58_d d1,
  d2; ext Uart.c Send_Pkt). Pointer stand-ins keep the full weight (corpus
  iic_write_pll). So do stand-ins set in a loop (ext PakUart.c
  AddDataToSend0).
- NOZXHOISTW: at -O 1, a named word local that is not set in a loop, and
  whose every use in a loop is a widening to a long, loses that loop's
  weight. Gold hoists the widening out of the loop into the frame; we
  model only the weight (ag60_s s1 against s2; ext global.c
  ServiceBootloadUpd).
- NOAREXCL: at -O 1, a common argument temporary (`.ar`) that is kept over
  a call is coloured last and takes RW0, RW1, RW7, RW6 and RW2 in that
  order. It never shares a register with another local (ag60_v v1-v5,
  ag60_u, ag60_t, ag60_q, ag58_d d1).
- NOPSSZTIE: at every level, two integer parameters' stand-ins that are
  still tied put the byte before the word (ag60_cb c1, c5; ext can.c
  CAN_buffer and its five copies).
- NOPSNM1: at -O 1, NOPSNAMED keeps a stand-in and the pointer set from it
  apart only when the pointer is read once. A pointer read twice or more
  may share the stand-in's register, and the stand-in then goes low
  (NOLEAFD0) as if they interfered (ag60_ps f2-f42, ag60_ps2 g4, g6; ext
  dma.c DMA_change_BAP).
Gains on ext: -O 1 637 -> 645, -O 3 579 -> 585, -O 4 540 -> 546,
-K SIZE 605 -> 611, -K SPEED 540 -> 546, no losses.
Open: a leaf's loop counter in RW5 (ag58_x): no ext function shows it,
and the gold rule is unclear. ag48_q's order, which NOPACROSS decides
(gold: buf, i, len). PrintTimerService, where gold always puts cnt first.
DMA_change_BAP_restart and DMA_restart: gold reads the io word for
`DER &= ~(1 << nCH)` into a low register and keeps the values in
RW4/RW5, while we use RW2/RW5 (NOIORMW5; making RW5 not first for it was
not enough). Two `.ar` values kept over a call may share a register
(ag60_r r3; not done). In ag60_ps2 g2 and g5, gold puts a pointer read once
in RW1 when the struct is 8 bytes. Gold copy-propagates `nLen + 1` into
nCRC in ag58_d d4, which is a code difference. GetPak_Uart, after
Send_Pkt, still has large code differences.
## -O 1 register order: steps weigh three halves, a byte call's widened copy, a product kept in one run (2027-01-01, agent 63)

Gold probes are in pa63 (ag63_a to ag63_s). Base 8a008cd (agent 60's
rules in): ext -O 1 648, -O 3 586, -O 4 546, -K SIZE 611, -K SPEED 546.
- NODEFHALF (opt.rs allocate_w0, the sort's weight step): gold counts a
  statement that steps a variable, or sets it from itself and a constant
  (`a++`, `a -= 4`, `a = a & 3`, `a = a + 1`), as three halves of a read
  where we counted two (a read and a setting), and a post-step whose old
  value is used (`while (a--)`, `x = a++`, `if (a++ == 7)`) as five halves
  (ag63_e p1-p11, ag63_f q1-q5, r1-r5, ag63_g c/d/f against e, ag63_r).
  `b += g` (a memory operand) is not such a setting (ag63_s s1-s16); a
  pre-step used as a value counts two (p5). Applied to named word and
  byte locals (not pointers, stand-ins or temporaries) in functions with
  no loop inside a loop: corpus af.c af_merge_heard ranks its nested
  counters otherwise. Ext Timer.c PrintTimerService (ag59_d f1, ag63_a).
  The comma's operands of a `for` step are statements too (corpus misc.c
  text_check `i++, p++`).
- NOBCVAN (opt.rs bc_vanish, allocate_w0; codegen.rs local_symbol): a
  named word set only to a byte call's value widened (`h = get_timer();`)
  and read only in the plain statements after each setting, in the same
  straight run, is gold's copy of the widened value: no home of its own
  (`._SYMBOL "h", V, 5, A, 0`), and its register is chosen as a kept
  argument value's (NOAREXCL): after the others, RW0, RW1, RW7, RW6, RW2,
  sharing with no one, at every level from -O 1; not barred from RW6/RW7
  by a long's work about (ag63_j j1, j4, j5, ag63_k w1, w2, w9-w13; not
  when set otherwise, w3-w5, w7, read in a loop after a setting outside,
  w6, in an if's arm, w8, or after the loop, w14). Ext tcp.c tcp_init
  (-O 1 and -K SIZE; at -O 3 and -O 4 its registers now match, the
  unrolled copies' lines do not).
- NOCSERUN (opt.rs allocate_w0): at -O 1 a `.cse` product (set to a
  multiplication) set and read only in one straight run of two or more
  nodes goes after the named locals and takes RW0, RW1, then RW4, RW5
  before RW2 (over a call in its run RW7, RW6); the read of it inside its
  first node makes it look live over the call before, which does not bar
  RW4/RW5 (ag63_o o1, o3, ag63_p p1, p3-p5: `s * 6` in RW4 beside a far
  table pointer in RL0). No ext gain: getODentry, which it was for, makes
  no such product in ours, because gold first copies the byte parameter
  into RW2 (a stand-in) and then keeps the product of that (ag63_q q1):
  parameter stand-in work.
Gains on ext: -O 1 648 -> 650, -K SIZE 611 -> 613, -O 0 846, -O 3 586,
-O 4 546, -K SPEED 546 unchanged, no losses.
Tried and dropped: a pointer stored through only by `p->m = x` left
unweighted (gold ag63_n n2, n3 and ag63_j j2, j3 put the loop counter
first) won CAN2_SendMessage but lost arp_init, udp_open,
udp_releasesocket, tcp_sendcontrol and tcp_sendreset at every level
(there the pointer is read outside the loop too). In ag63_n n2 the order
is already counter first; the pointer still lands in RW0 after the sort.
Open: SendFifoCanMsg: gold keeps the one-statement product `nCAN * 2` in
RW4 and the volatile read's value in RW5; with a one-node NOCSERUN the
allocator gives RW4 but the code's temporary then takes RW4 and the
product moves to RW2. InitNDD (a leaf, the outer counter before the
heavier inner one) and ip_check_cs (a stand-in before a counter) are loop
counter and stand-in order (agent 60's). Tie-breaks among named locals:
gold puts the one set later first (ag63_c t1-t3); ours follows NOACRTIE
and NOTIEDJ there. Many of the "reg choice" cluster are CSE differences
(decrement_timers, resetSDOline: gold keeps `i * 6` across an if's test
and arm).

- NOCSERUN (agent 63) is OFF by default (on only with CSERUN=1): it lets a
  kept product take RW4/RW5 past the NOX45CALL guard (which exists against
  wrong code) and gains no ext function; whole-program checks were clean with
  it on, but the risk is not worth no gain. Turn it on again only with a gain
  and a wrong-code argument for the guard.
## -O 1 kept long widenings, a long call value in an if's `&&`, for-loop constant starts, constants on the left (2027-01-01, agent 62)

Gold probes are in pa62 (ag62_a to ag62_l). Cluster worked: which locals
get a register at all (agent 59's ranking); most of its members turned
out to hinge on code shape, not on the allocator's weights.
- NOWIDLH, NOGWIDLH (opt.rs loop_hoist_x's cand): at -O 1 gold keeps a
  byte or word variable widened to a long, `(long)k`, read in a for loop
  and set in none, in a long of its own set before the loop (a `.lh`):
  a local's or parameter's (NOWIDLH), a scalar global's (NOGWIDLH, with
  the global-read rules: no call, no store to memory). Not where the
  widening is all of a plain store to a named variable, `gl = k`, `s = k`
  (ag62_c f4, ag62_d f3, ag62_e f1): that one is made where it stands.
  A member, an element or a pointer's target stored so reads the kept
  value (ag62_d f4, ag62_e f2-f4). While and do loops: gold keeps it
  too (ag62_c f8, ag62_d f6), not done.
- NOGWIDST: for a global's widening a store to another named scalar
  global is not a store to it (ag62_c f9, ag62_d f11).
- NOWIDRANK (allocate_w0, long path): such a `.lh` takes RL0 only when
  the named locals and stand-ins it meets leave a pair of RW0-RW2 (a long
  counting two); a named local the forwarding leaves in A counts where a
  loop reads or sets it (ag62_a f1, f3, ag62_j p1-p7; ext system.c itoa,
  sdo.c readNetworkDict and writeNetworkDict keep it in the frame).
- NOFWDANDL: NOIFLAND's first operand of an if's `&&`/`||` now also a
  long set from a call (`objDict = getODentry(..); if (objDict == 0 &&
  ..)`: ORW A, no RL0; ag62_a f1, f4).
- NOFORKINIT (opt.rs for_init_const, before local_const): `for (x = K;
  ..)`, x a plain integer local set nowhere in the loop: K read for x in
  the test, the step and the body (gold probes ag62_f f2-f4, all levels
  from -O 1; ext pdo.c sendPDOrequest `ind`). Widened constants are folded
  in statements, not in tests, where a byte's constant against an
  unsigned byte compares unsigned (BHI).
- NOWFGKINIT (codegen rotated_loop_in): at -O 3 a loop whose setting was
  left a bare constant by that is guarded as NOWFGINIT's (ag62_f at -O 3).
- NOKLCMPW, NOKLCMPF (codegen compare_body), at every level: a word
  compare with a constant on the left, `0 < g`, `5 == x`, reads the
  operand first, then MOVN and CMPW A (0-15) or CMPW A, #k (CWBNE for
  `!=`), the branch swapped (ag62_g, ag62_h f1-f7, ag62_i f6, f7 at -O 0);
  NOKLCMPF: a far or pointed-to operand, a byte one widened, too
  (ag62_k, ag62_l).
Gains on ext (base 8a008cd): -O 3 586 -> 588, -O 4 546 -> 548, -K SPEED
546 -> 548 (sendPDOrequest in both projects), no losses; -O 1 648 and -K
SIZE 611 unchanged: sendPDOrequest is exact at -O 1 and -K SIZE but its
chunk ends with proceedPDO's parameter line (`m` in RW2, gold the frame).
Open: readNetworkDict and writeNetworkDict are nearer in their widening
but have row temporaries in the frame and a parameter stand-in in RW1;
`m = k` copied and then only widened (ag62_c f3): gold keeps the dead
store to RW0; `(long)k << 2` and `* 4` kept whole (ag62_d f7, f8); the
widening in while and do loops; two kept widenings' labels (ag62_e f7:
gold skips two numbers); a leaf's counter in RW5 beside a frame widening
(ag62_j p7, agent 60's open item).

## -O 1 ext: indexed global reads, loop entry after a load-store, and-chain tests, dead aggregate stores (2027-01-01, agent 64)
Probes are in pa64.
- NOGIXADD: in cse_globals, a global whose weight is 3 or 4 also counts
  its computed-index reads. Only reads that are not stored to count, and
  only at or after the node of its first other reference. This is enough
  to keep a `.g` (ag64_b g3, g5, g8, g9, ag64_c h1, h3-h5, h8, ag64_f
  k1-k7; ext write_spi_reg now keeps the `.g`).
- NOBLKLDST: a store to a global straight after a load from memory
  (`@A`, `LI_*`, `_*` or `@RWn`, not `@RW3`) no longer makes a loop start
  at its test (ag64_g m1, m4-m7, ag64_h n2, n6-n8, n10).
- NOSCANDR: at -O 1, cse_scaled skips a group whose first occurrence in
  evaluation order is under the right operand of `&&` or `||` (ag64_i i1,
  i4; ext getODentry, which now has the same code).
- NOFPSTINC: `*p++ = r` through a far pointer held in a long register
  stores through it and then adds the step with ADDL/MOVL (ext
  CopyLoaderToRam).
- NOPINCFRF: `*p++` read through a far pointer in the frame loads the
  pointer into RL0, reads, then adds the step to the frame copy (ext
  tcp_check_cs).
- NOKARGLATE: a constant `c++` argument that karg_split moves to a store
  before the call, when it is the last argument, goes back into that
  argument as `(c = n, n)` and keeps the statement's line (karg_fuse).
  The local is not read elsewhere in the call.
- NOINVCHLN: at -O 1, the last test of an `&&` chain keeps its branch over
  the arm's `BRA` when its own test has no line record and the test before
  it goes to the same place (`if (a == 0 && m > 2) continue;`: ag64_p p1,
  p2, p4, p6, p7, ag64_q q1, q4, q6, q7). If a line record comes before the
  last test, the branch is still inverted (p5, q2, q5).
- NODEADAGG: at -O 1 and up, stores into a local struct or array that is
  never read are dropped. This applies only when the local's address never
  leaves those stores, the lvalue is inside the aggregate (never through a
  pointer read out of it) and nothing is volatile. Each store leaves a
  `0;` with its line (ag64_r f4 = ag59_b f4, ag64_s s2, s3; better at
  -O 3, -O 4 and -K SIZE too).
Gains on ext, on f9651f7: -O 1 650 -> 652 (CopyLoaderToRam,
tcp_check_cs), -K SIZE 613 -> 614 (CopyLoaderToRam). -O 3 (588), -O 4
(548) and -K SPEED (548) are unchanged, with no losses.
Open: write_spi_reg now keeps the `.g` but puts it in the other register
order from `i` (gold: `i` in RW0 with 4 loops; ag64_d d2, d3, ag64_f f1).
setODentry's dwSize is kept in a register where gold uses the frame.
ip_check_cs and the ag64_g m1 tail differ by register choice, which is
allocator work. DriverCanOpen: same_test_k threads a `BNC` across
statements where gold does not (ag64_e e2); turning it off loses corpus
functions, so it needs a narrower rule. sbrk needs `brk_siz + size`
across an if. Bootloader write: gold keeps `adr & 0xFFF000` in RL2 for
both addresses and hoists `wdata & DQ7` into the frame (ag64_n n1-n3).
ltoa: after NOINVCHLN, gold has a loop-entry `BRA` and keeps `found` in
the frame and `ch` in RW2 (ag64_o o1). bufsearch: gold loads the
position once into RW4. ag59_b f1: gold folds the struct parameter's
element into MOVEA.
## -O 1 register order: long stand-ins first when written, depth-two loops weigh linearly, a call-only array address (2027-01-01, agent 66)
Probes in pa66 (ag66_*.c). allocate_w0 only.
- NOLPSWR (NOLPSFIRST block): a long integer parameter's stand-in goes
  first into RL0 even when written (`x = x / 10`, `x >>= 4`), also ahead
  of a counter live across a call (ag66_p p1-p7; ext uart.c putdec).
- NOD2LIN: at -O 1 and -K SIZE, in a function whose deepest loop is two
  deep, a reference at depth two weighs 20, not 100 (function `lw`):
  gold's inner counter is about 60, an invariant read at depth two about
  21, read and set about 41 (ag66_y, ag66_z A/B, ag66_w, ag66_u; ext
  HighDensPageWrite, proceedPDO's `m` now in the frame). Not deeper
  loops: depth three looks linear too (about 30) but corpus
  af_demote_freq's hoisted rows break with it. Not -O 3: gold keeps
  proceedPDO's `m` in RW2 there.
- NOFAXARG: in such a function a local array's kept address only passed
  to calls is not weighted three times (ag66_sr s1, s3-s5; ext ser.c main).
Gains on ext (base f9651f7): -O 1 650 -> 654 (sendPDOrequest in both
projects, HighDensByteWrite, putbytehex), -K SIZE 613 -> 618 (the same
and InitNDD); -O 3 588, -O 4 548, -K SPEED 548 unchanged; no losses.
Open: SendCanBuf/SendCanBuf_R (CanSendMsg, CanSendMsg_R): a stepped
pointer stand-in and a length stand-in, both across a call, and an
inner counter: gold gives buf RW0, i RW1, len RW2 while len is lighter,
i RW0, len RW1, buf RW2 when heavier (ag66_a-n); no pairwise rule with
thresholds under an insertion sort fits (pa66 fit.py, fit2.py).
erase (fwait): gold gives the far pointer parameter's stand-in RL0 ahead
of the named far pointer seq_AAAA (weight 4), which NOLONGFIRST/NOFPLFIRST
put first; ag66_e e1-e4 disagree on simple variants, not solved.
https_loadbuffer, udp_send, SendFifoCanMsg, CAN_ReceiveMessage: parameter
lines inside CSE-heavy functions (agent 65's area). readNetworkDict
(lead 3): gold makes no stand-in for bus_id (six reads) and keeps a row
`@RW1+_readNetworkDictWaited`; not done. Agent 62's widening items not
started. Gold drops a repeated identical store (`a[0] = b; a[0] = b;`),
which spoilt probes ag66_v.
## -O 1 values kept across an if's test and its arm: a run's product, a loop's row, a called function pointer (2027-01-01, agent 65)
Gold probes pa65 ag65_a-ag65_f, ag65_q, ag65_q2 (copy of ag63_q).
- NOKPRUN, NOKPSET1 (opt.rs allocate_w0): cserun is on again. Only a key
  whose first node is the value's own setting `(.cse = rhs, ..)` and reads
  neither the key nor a call (NOKPSET1) is let past the NOX45CALL guard.
  That guard is not weakened for any other value (ag65_q q1-q3, ag65_q2;
  ext objacces.c getODentry: the byte parameter's copy in RW2, the product
  in RW4). CSERUN=1 keeps the old wider opt-in.
- NOSCCOND (cse_scaled): a scaled index's finds that lie only under
  `&&`/`||`/`?:` right operands, ahead of the first unconditional one, are
  left out of the function-wide group (getODentry).
- NOCTCOMMA, NOCTLAND (try_else_step): the kept test value is found past a
  leading `.cse`/`.csb` setting and, in a pure `&&` chain, in its rightmost
  conjunct (ag65_a a2, a3, a5, a9). NOMREFCT (codegen mem_ref) looks
  through the `.ct` setting, so the -O 3 labels stay as they were.
- NOCSBCHAIN, NOCSBSTEP (cse_block): in a loop, a row `i * size` read by
  the first test of an `&&`/`||` chain is kept over the test and the arm,
  and an arm that steps the element counts (ag65_c c2-c4, c7, c9).
- NOCTLLOOP, NOCTLFR, NOCTLSTEP: a long `.ct` that is stepped and stored
  back, used only in a loop, is ranked by weight and is left in the frame
  when no pair is free. It gets `MOVL @RW3+-4, A` as in gold (c4; ext
  timers.c decrement_timers). NOCTLSTEP: one only read, `min = .ct`,
  keeps RL0 (corpus tmo_add, rds_pi_fast_match).
- NOCSBCTTIE: at equal weight a `.csb` goes before a `.ct`.
- NOCTLNEG: in a loop, a signed step is added as a negative constant,
  `ADDW A, #-1` or `MOVX A, #-1; EXTW; ADDL` (ag65_d d1, d2). Unsigned
  stays SUBL. NOCTLSUB (codegen, after gsink): the reload of a frame
  `.ct` before `SUBL A, #k` is dropped.
- NOKFNPTR (opt.rs ct_fnptr), NOKFNFIRST, NORHSONLY, NOCMPLSETR: `if
  (p[i].f != NULL) p[i].f(..)` keeps the pointer from the test as the
  callee (ag65_f f1-f3). It ranks first and takes RL0. It is not made to
  clash with an index read only inside its own setting and dead after
  (NORHSONLY, the NOLINTRA exception). The test compares against that
  pair, `CMPL A, RL0` (NOCMPLSETR). Applies from -O 1 up.
Gains on ext (base f9651f7): -O 1 650 -> 651, -O 3 588 -> 589, -O 4 548
-> 549, -K SIZE 613 -> 614, -K SPEED 548 -> 549
(canOpenDriver.c receiveMsgHandler_), no losses. Nearer but not exact:
getODentry (6 -> 2 lines: the next function's parameter line),
resetSDOline (64 -> 46), decrement_timers (46 -> 24), receiveMsgHandler
(45 -> 36).
Open: a byte counter in a loop gets RW1 and the row RW0 in gold, the
other way round in ours (d1, d3, decrement_timers). A long or byte member
at a nonzero offset in a loop is reached by `MOVEA RW4, @RWn+sym;
@RW4+off` in gold (c4, c9, d3). In a for loop whose body ends with
`if (A && B)`, B an element read, gold numbers one label more before the
exit label (ag65_e e2, e3). In SendFifoCanMsg gold has `nCAN * 2` in RW4
for one test, the volatile read in RW5, and `MOVW A, #LI_2; ADDW A, RW4;
MOV A, @A`.

## Agent 67: -O 1 ext items left open by agent 64 (probes pa67 ag67_*)
- NOSTAGG: same_test_k no longer threads a repeated test over code that
  names a struct or array global (AGG_GLOBALS). A scalar global is still
  followed (ag67_a a2, a6), and so is a value held in a register (b4).
  Probes: ag67_a a1, ag67_b b1-b3, b6, ext DriverCanOpen.
- NOKLOGLN: at -O 1 and up, an `if` whose test is `&&` or `||` of
  constants only gives no line record of its own (ag67_e e1, e4).
- NOEGCMP: a word global read through its kept address and cast (an enum)
  against a call's value compares as a word (ag67_g g1,
  `lastState != getState()`).
- NOZLCMP: at -O 1 and up, a word `==` or `!=` against 0 on either side
  is put as `x == 0` (ag67_q q1-q5, ag67_r2 r6, r7; not r8, r9).
- NOARHOLD: a local arithmetic value (cse_arith) that a statement stores
  into a plain integer local is read again from that local while neither
  changes, with no new `.ar` (ag67_w w1, w3-w6, ag58_d d4). This needs a
  value that does not read the local itself and has no store, step or
  call inside. Without that check it gave wrong code in generated
  programs (`r = (r & 255) + (1 << n); r &= 8191;` twice in a row: the
  second statement was taken to be r already, at -O 1 and -O 3).
- NODEADACC: at -O 1 and up, a local that is stepped or compound-assigned
  inside a loop is kept even when it is never read, because gold carries
  it round the loop (ag67_z z1, z3-z5, z7, z8, z10-z12, ag64_f k5). It is
  still dropped outside a loop (z2, z6).
- NOARRL2: at -O 1, a long `.ar` that is live out of no call gets RL2
  (ag67_n n1, n3, ext write).
- NOARSKIP: when `.ar` values miss a register, only those are left to be
  worked out again on the retry; the old code dropped them all. It is
  capped at 4 tries, and keys are by variable number so that each try
  matches the last (ag67_n4, ext write).
- NOVCALLSH: a temporary before a statement that sets an unnamed local
  (a switch's value) from a call may take that local's low register,
  RW0 included (ag67_p p2, p3, ag67_v v1, ag67_x x1-x3, ext
  DriverCanOpen: `(*STATE_BLOCK) |=` in RW1). It applies only to a switch
  value (`swld`); a kept common value is left alone (ext
  masterReadNodeState, where a wider version lost).
Gains on ext, on 3dd048b: -O 1 652 -> 653 (DriverCanOpen in one of the two
copies). -O 0, -O 3, -O 4, -K SIZE and -K SPEED are unchanged, with no
losses.
Open: the other DriverCanOpen copy differs in frame and `.g` placement.
sbrk (`brk_siz + size` kept over an if into its arms) overlaps agent 65's
CSE across if tests and arms (ag67_o o1-o6). In write, gold hoists
`wdata & 0x80` out of the loop into a frame temporary and keeps adr's
stand-in in the frame (agent 66's area); n1 uses RL2 for a later `*adr`
scratch where ours uses RL0. bufsearch has two issues: a load CSE of a
frame local into RW4, and gold's layout of the step label and lines when
the then-arm holds an inner if with return or break (ag67_s s1, s2, s5,
ag67_t t1, t3, t7). ag59_b f1 is a wider family of struct-parameter
element indexing (ag67_u u1-u7). ag58_d d4 differs only in the nCRC and
nCH register order, and w6 (`nLen*3`) is open. k5 keeps S1[1] in RW4 for
repeated reads. DIOv2/PIN main's `.g` order is allocator work. Label
numbering after `if (1)` whose live arm ends in an if is open (ag67_l,
ag67_e e2, e3). ag67_b b7: gold keeps a struct member it has just tested
in RW4 for the next statement, and ours reads it again.
## -O 1 loop labels and entry: a lone if in a stepped loop, loops after loops, kept widenings in while and do loops, long products kept whole, `buf[i - k]` (2027-01-01, agent 68)
Probes in pa68 (ag68_*.c; ag68_p62*.c are copies of pa62's).
- NOIFSTEPEND: -O 1 and -K SIZE, a stepped loop whose body is one if
  without an else (falling through, no continue) and whose step label
  was taken before the body: gold numbers the if's labels from that
  number and the step's after them, the if's end label being the step's
  (ag68_e f2-f4, f6, ag68_a, ag62_e f7). Not with arms that return
  (ext GetError, font_getChar, https_searchsession).
- NOINNESTPRI: a loop inside the outermost loop of a function where
  another loop came before that outermost loop is entered at its test,
  whatever it calls or stands behind (ag68_l fa1, fc1, fd1, fe1, wa, wc,
  we, ag68_k, ag68_j p1, p3, p4, ag68_i). The enclosing loop counts only
  at the outermost level (counting each enclosing loop spoilt ObrCmd).
- NOBRKSTEP: a stepped loop led by `if (c) break;` numbers the then's
  label first, as a braced break does (ag68_s a2, a6, ag68_t k1-k4,
  ag68_r, ag68_q, ag68_o). Setting brk_aft there instead lost corpus
  functions.
- NOLASTIFSTEP: a later loop whose body ends in an if without an else
  gives that if's end label to the step (ag68_i).
- NONESTIF: a block with an if or a switch before its first loop is not
  "nested" for loop entry (ag68_v, ag68_l fa0, fe0, ag68_m q4, q5).
- NOLHCASG: `k op= y`, k a short integer and y a long, reads the kept
  widening: `k = (T)(.lh op y)` (ag68_i).
- NOINVCHKS: NOINVCHLN at -K SIZE too (ag68_u c1, c3, c4).
- NOFRIDXSUB: a local array's `buf[i - k]` folds -k into the frame
  displacement, as NOFRIDXK does for `+ k` (ag68_x d1, d3, d4).
- NOWIDWH: -O 1, a local's widening read in a while or do loop (no loop
  inside) and set nowhere in it is kept in `.lh` set before the loop,
  the loop's line not given again (ag62_c f8, ag62_d f6). No ext change.
- NOLHP2L (loop_hoist_x cand): -O 1, a widened local's long product by a
  power of two, or its shift left by a constant, is kept whole, with no
  widened copy (ag62_d f7, f8, ag68_y y1, y2, y5, y7, y8 in a while
  loop). No ext change. Open: with the plain widening also read in the
  loop, gold keeps both, the product in the frame; ours drops the
  product's keep somewhere after loop_hoist (ag68_y y3, y4), and nested
  loops differ (y9).
Gains on ext (base 01c88c2): -O 1 656 -> 658 (system.c itoa, ltoa); -O 0
846, -O 3 588, -O 4 548, -K SIZE 619, -K SPEED 548 unchanged; no losses.
conv_dec_R and putdec are 3 lines closer.
Open: itoa at -K SIZE is a parameter stand-in choice (gold `ch` in RW2).
conv_dec_R/putdec: gold evaluates a helper-call right side (`x % 10`,
MODUL) before the element's address (ag68_x d5, ag68_w c1). ag68_w c2,
c4: our allocation fails and falls back to -O 0 code (PLAIN_FNS).
NOLHNEST: gold reads the outer `.lh` in an inner loop with no RL0 copy
(ag68_j p1). DrawDMAStatus: one repeated `._LINE` in gold, probably a
preprocessor artefact. Not started: the dead store after `m = k` (ag62_c f3), readNetworkDict and
writeNetworkDict rows, SendCanBuf/SendCanBuf_R and erase allocator items.
## -O 1 loop rows: the counter's register, a member through MOVEA, the spare label's place; frame `.ct` at every level (2027-01-01, agent 69)
Gold probes in pa69 (ag69_*.c; ag69_d, ag69_e* and ag69_f are copies of agent 65's).
- NOSPSWAP (codegen If): a stepped loop's last if, no else, its test an
  `&&`/`||` chain whose labels (a chain's spare) are taken after the
  else's, the step label taken just before the if: the else takes the
  last number the test took and the spare the else's; the then takes the
  step's number and the step the then's (ag69_l1 f2, f3, f6, f8, f10,
  ag69_d d1, d2, d5, ag65_e2, e3). Not when a `continue` earlier in the
  body already jumps to the step (wrong code in mg m34 in a first try).
- NOLPCWORD, NOLPCHEAVY, NOLPCLONG, NOLPCROW (allocate_w0, the NOCSBLOOPR
  rule): a leaf's loop counter beside a kept row `.csb`. A word counter
  takes RW0 while the row, counted 10 a reference, the setting too,
  weighs no more than the counter (about three reads of the row after its
  setting put the row first); otherwise, and for a byte counter, RW1
  (ag69_r h1-h28, ag69_t t1-t9, ag69_w w3, w4). NOLPCHEAVY: so too where
  the counter was kept low. NOLPCLONG: a byte counter with a long about
  (a frame `.ct`) RW1 too (ext timers.c decrement_timers). NOLPCROW: a
  row set and read only within one test counts as a kept row (ag69_r h5,
  h12).
- NOIXMLOOP (codegen mem_operand, Member): in a loop, a word or long
  member at a nonzero offset from an element at a kept row in RW0-RW3 is
  reached by `MOVEA RW4, @RWn+sym; @RW4+off`, whatever was read through
  the row before (ag69_m m1-m3, m7, ag69_r h2, h6, ag69_d d3). Asked twice
  in a row (a store after its read) the MOVEA is made once.
- NOCTLALL: agent 65's NOCTLLOOP, NOCTLFR, NOCTLNEG and NOCTLSUB, -O 1
  only before, now at every optimising level (ext decrement_timers at
  -O 3, -O 4, -K SIZE, -K SPEED).
Gains on ext (base e0bc3e1): -O 1 657 -> 658, -O 3 589 -> 590, -O 4 549
-> 550, -K SIZE 620 -> 621, -K SPEED 549 -> 550 (timers.c
decrement_timers), no losses; -O 0 846 unchanged.
Open: resetSDOline and receiveMsgHandler differ for other reasons now
(resetSDOline: gold keeps the straight-line row in RW4 and copies it to
RW0 for the loop; receiveMsgHandler: frame layout and RL0 for the
callee). ag65_f f2 (gold `fc` in RW4: set, read once by the next node,
no call there) was tried as a rule and lost a corpus function; not kept.
SendFifoCanMsg (lead 3) now differs in more than the product (parameter
copy, pM in the frame), not done. Still open in the probes: ag69_w w5
(a long product through MULL: gold's counter RW1), ag69_t t10 (row read
only in a test, counter RW5 in ours), ag69_n n1/n8/n9 (`tc[i].v--` in a
loop: gold adds -1 with MOVX/EXTW/ADDL, ours DECL), n4-n7 (rows outside
kept rows), ag69_l1 f8 (gold computes the row after the first, non-row
test), ag69_w w4 (gold reads the member at offset 0 through the RW4
MOVEA just made, `@RW4`). ext DrawDMAStatus: gold repeats `._LINE 0, 166` once after the
sixth sprintf only; no rule found.

## Agent 71: helper-call values in RL2, widenings in nested loops, break arms, a self-reading value carried in A (2027-01-01, probes pa71 ag71_*)
- WRONG CODE fixed (NOSUBSELF, opt.rs, in_a): a local set from a call and
  then from a value reading itself (`u = rb(); u = u + 3; use(u);`) was
  carried in A; the value was put in its own place round after round,
  giving `MOVN A, #3; ADDW A` eight times and a store of the call's value
  through RW0 as an address. Such a local is no longer carried in A
  (ag71_u, ag71_t t3). It was already in the base, at -O 1 and up.
- NOHXFIRST (codegen.rs, the NOLHELPRL0 block): the -O 0 rule that
  computes a helper call's right side (`x % 10`, MODUL) before the
  element address now runs at -O 1 and up too. With RW0:RW1 held by
  register locals, the value goes in RL2 and the address in a free RW0,
  RW1 or RW7 (ag68_x d5, ag68_w c1; ext conv_dec_R, putdec).
- NOWIDSAME (codegen.rs, same_cp and assign0): a byte widened into a word
  local that shares its register makes no code.
- NOWIDNEST (opt.rs, loop_hoist): a widening `.lh` that the outer loop
  reads only inside one inner loop gets no nest copy (ag68_j p1, p2).
- NOEXITARM (opt.rs, Cfg): -O 1 and -K SIZE only. An if arm of the
  innermost loop body with no loop, if or switch inside, ending in break
  or return, is weighed at the depth it leaves to (ext itoa, ltoa at -K
  SIZE). At -O 3 it lost r1001 af_store_freq, so it is gated off there.
  Open: gold does not lower a break arm leaving an inner loop (ag71_h h1).
- NODEADVST (opt.rs, peephole): a register local's store of a call's
  value, set again before any read in straight-line code, is dropped
  (ag71_t t1). Gold keeps the store when the value is computed (ext Sio.c
  SetInvertSIO, system.c hextoascii), so only a call's value is dropped.
- DBGPLAINFN (main.rs, debug only): prints the HOLD and PLAIN retries.
Gains on ext (base 715c7ab): -O 1 660 -> 662 (conv_dec_R, putdec), -K SIZE
620 -> 624 (conv_dec_R, putdec, itoa, ltoa); -O 0 846, -O 3 589, -O 4 549,
-K SPEED 549 unchanged; no losses.
Open: SDOmGR falls back to plain code at -O 1 and -O 3 (ours takes RW0
for `4 - x` while a .csb row is in RW0; gold keeps the row in the frame
and uses RW4). Generated programs fall back often, for many reasons (not
chased). ag71_w c3: gold reads `AS[(unsigned int)x]`, x in RL0, as
`MOV A, @RW0+_AS`. ag71_t t4: gold keeps u in A, not RW4.
tftps_eventlistener: dead store fixed, but a `_tftps+10` compare and DECW
still differ. ag71_s s1: an odd NCC/MOVN/NEGW boolean for
`tr[bus][line].c < 5`; right, but not gold's. Leads 4 (NOLHP2L y3, y4, y9)
and 6 (ag62_c f3, gold keeps the dead `MOVW RW0, @RW3+6`) not done. -O 3
does not hoist widenings as gold does (ours gates them to below -O 3).

## Agent 70: -O 1 ext leads from agent 67 (probes pa70 ag70_*)
- NOAVSTGV: in the avail pass, a constant stored to a plain scalar global
  by its name (not volatile) kills only what is read of that global, so a
  member of another global structure stays kept over it (ag70_c c2,
  c5-c8, ag67_b b7). It is for constants only: a stored value that was
  read (a union member stored to a global) lost corpus af.c.
- NOELHOLD: at -O 1 and up, a byte element `buf[i +- k] = v / d` (or
  `tab[v % d]`) where the value is a long helper call: the value goes in
  RL0 (RL2 when RW0 is busy), the element address in RW4 (RW1 or RW7),
  then the store (ag70_k k1-k7, ag70_h h2-h5, ag70_j j1-j4; ext
  conv_dec_R, putdec).
- NOUBSELF: NOSELFCP also covers a store from an unsigned byte, with the
  word kept clean (ag70_p p1, p3, ext putdec `i = len`).
- NOCALLCARRY: `x = f(); x <<= 8;` where f returns an unsigned byte keeps
  the value in A for the shift, as NOCARRYSHL does for `*p++`, on the
  same line too (ag70_r r1, r2, ag70_q q1, q5). It is not used when
  another plain store to a local shares that line.
- NOKEPTRCMP: a word compared with a kept value set on the right from
  memory: the kept register is loaded from memory first, then the left is
  read and compared with the register. This covers a register local on
  the left too (ag70_d d5, d7, ag70_y y3).
- NOCSGMSTEP: cse_gmem's if form (NOCSGMIF) takes `m--`, `m++` or
  `m +-= k` of the key as the last read of an arm, done as `m = t - 1`
  from the register (ag70_t3 t1-t6, ag70_x x10).
- NOEXVARM: cse_ifexitval (NOIFEXV), for a word member of a global
  structure, also reads the test's later reads and the arm's leading
  reads from `.cv`. This goes into a nested if's arms and stops at a
  call or at a store other than to a plain variable or another member
  (ag70_z z2, z3, z7, z8).
Gains on ext, on 0e208ec: -O 1 658 -> 660 and -K SIZE 620 -> 622
(conv_dec_R, putdec). -O 0, -O 3, -O 4 and -K SPEED are unchanged, with
no losses.
Open: tftps_eventlistener at -O 1 still differs. Gold shares `.cv` with
the dead loop counter's RW0, where ours takes RW6 (allocator work).
ag70_z z1 and z5 differ only in register order. z6 (`||` with the kept
value) has a label-numbering drift. For the real-call store form
`buf[i +- k] = f(x)`, gold puts the index in RW0 first and adds the base
after the call (ag70_i i1, i5-i7, ag70_h h1, h8). An int helper with k
puts the address first (i2, i5). gold writes `SUBW A, #-1` for
`(i - m) + off` (ag70_w w3, w13, ag70_v v5). conv_dec_R at -O 3 and -O 4
is label-only, from an extra label in the earlier _write_MHX_com_R.
`x = f(); x op= k` for other shifts and adds is not done yet (ag70_q q3,
q6, q7, ag70_r r4). bufsearch step layout, the write hoist and RL2,
ag58_d d4 (allocator) and the struct-parameter element folding
(ag70_u: no ext function at -O 1 uses it) are still open.
## -O 1 loop decrements as `+= -k`, a leaf's hoisted row in RW4, a one-test product kept in RW4 (2027-01-01, agent 72)

Probes pa72 ag72_* (and a copy of ag69_n). Base bcb96f8.
- NOLPADDNEG (opt.rs loop_addneg, run after cse_lsplit at -O 1 and up):
  in a loop, an element (`a[i]`, `p[i].m`, with no bitfield) that is
  stepped down is rewritten as gold adds a negative constant:
  `e = e - k` and `e -= k` become `e += -k`, and `--e` / `e--` (signed
  word or long, not volatile) become `e += -1`, giving gold's
  `MOVX A, #-1; EXTW; ADDL` where ours had DECL (ag69_n n1, n8, n9,
  ag72_n, ag72_m, ag72_c). A right-hand `x - k` becomes `x + -k` too,
  but not under a dereference, an address or a member (index arithmetic
  stays as it was), and for a long only when `x` is a variable. The
  constant takes the target's type. An int one on a long lost the EXTW
  (wrong code, found by structgen 78159 in COMPACT and LARGE and fixed
  before commit). `e = e - k` is rewritten only when the subtraction is
  as wide as `e`.
- NOCSELHLEAF: the NOCSELH45 rule (the straight-line row kept in RW4 and
  copied for the loop's hoisted value) now also applies in a leaf, but
  not when the value is still live after the loop (ag72_r r7, ag72_s s1,
  s2, s3, s6, s8, ext sdo.c resetSDOline in both copies; r6 keeps RW0).
- NOCSEHI4 (codegen cseb_store): at -O 1, a `.cse` value in RW4 or RW5
  is stored through even when CSEB_USES does not list it, provided the
  other high register is not a kept local (ag72_s).
- NOCSELHKEEP (finalize_regs): VW4 of the NOCSELH45 rule stays in RW4
  when its span has no label, branch or call, and no code register
  other than RW5 touches RW4 or RW5.
- NOSUMLHK (cse_scaled, NO2DIX): a loop's hoisted `.lh = s1 + s2` of the
  same two scaled indexes counts as a use of the kept sum and reads it
  (ag72_r r3: one store, then the loop).
- NOBCNTLH: a named byte counter of a loop whose init sets `.lh` from a
  `.cse` prefers RW1 before RW0 (ag72_r).
- NOKPONE, NOKP1KEEP (lead 3, ext canOpenDriver.c SendFifoCanMsg): a
  `.cse` word product used in one node only, with no call and not live
  out, prefers RW4 after RW0 and RW1 (every optimising level). In
  finalize, when it is in RW4 and read only by plain
  `MOV A, @VW4+sym` loads in straight code with exactly one code
  temporary, the temporary is moved to RW5 and the product kept. The
  loads then become gold's `MOVW A, #sym; ADDW A, RW4; MOV A, @A`. The
  span runs to the end of the statement, so the temporary's later reads
  are renamed too. The temporary must be set before it is read, and set
  again before any read after the span (without that the first try gave
  "a register given twice" and fell back).
Gains on ext: -O 1 661 -> 664 (both resetSDOline, SendFifoCanMsg);
-O 3 590 -> 591, -O 4 550 -> 551, -K SIZE 621 -> 622, -K SPEED
550 -> 551 (SendFifoCanMsg); -O 0 846 unchanged; no losses. Corpus
functions unchanged at every level.
Open: the MB96F330 copy of SendFifoCanMsg (gold keeps pM in RW2 and the
parameter unloaded; ours keeps nCAN in RW1 and pM in the frame).
receiveMsgHandler (gold copies the struct's long to the frame before the
shift and calls through the frame, ours through RL0: not tried).
SendCanBuf/CanSendMsg and erase/fwait (lead 6: gold loads the far
pointer parameter into RL0 at entry and keeps the two row sums in the
frame): not tried. ext dma.c DMA_change_BAP_restart: gold keeps
`~(1 << n)` in RW4 after the shift's own `MOVW RW4, RW0`, ours RW2; a
keep rule made it RW2 -> RW4 but gold's register for the shift count
(RW5) also differs in a probe (ag72_d d1, d2), so it was not kept.
ag72_r r4, r6 (RW0 for a row read after the loop: still `MOVEA` per
store in ours) are still open.

## Agent 73: -O 1 ext register allocation: common values beside volatile member op=, `.cv` in and-chains, fallbacks (2027-01-01, probes pa73 ag73_*)

- NOARLEAF01: in a leaf function with the volatile-member form on
  (io5), a kept `.ar` value takes [RW0, RW1, RW4, RW5, RW2, RW6, RW7].
  Where its node does a volatile or io member word `op=` with a computed
  right side, the register of the word's read temporary (the first free
  one) is left to it, and RW4 is dropped when the value lives over a
  shift through R0 (ag73_b b1, b2, ag73_e e1, e3; ext
  DMA_change_BAP_restart, DMA_restart). Such a value in RW4/RW5 is not
  moved off it in finalize_regs when no label, branch or physical
  register comes in its range (ARLF45).
- NOCNTLOW: a leaf parameter stand-in read as a shift count and live
  after it takes [RW0, RW1, RW2, RW6, RW7], and so does a pointer sharing
  its register (ag73_b).
- NOPSNMALL: the -O 1 stand-in/pointer sharing (NOPSNM1) at every level
  (ext DMA_change_BAP_restart at -O 3 and -K SIZE).
- NOAR4SP: cse_arith at -O 4 and -K SPEED too (ext DMA_change_BAP,
  DMA_change_BAP_restart).
- NOCVLEAD: an `&&` operand reading `.cv` counts as a memory reference
  for the spare label and repeated `._LINE` (ag73_k k1, k5).
- NOCVUE: a `.cv` set in a test's first operand and read in a later one
  is not upward-exposed; it was live back to the entry and took RW6 (ext
  tftps_eventlistener; ag73_z z2-z4, z6-z8).
- NOKRCCAST: kept_right_cmp sees through a size-keeping integer cast on
  both sides (UINT16 compares in tftps_eventlistener).
- Fallbacks to -O 0 code in generated programs, no gold probe (they made
  whole functions plain): NOBLKSAVE2 (bankchk::alloc: RW0 saved again
  for a second block copy just after one is restored is not known in the
  code before; localgen local arrays with initialisers gave "a register
  given twice"), NOINCALL45 (a temporary set and read only within one
  node that calls, a runtime helper too, not in RW4/RW5), NOLR2SH (RL2
  not for a long live over another node's shift through R0; fl79004 f2).
Gains on ext, on b4add3b: -O 1 663 -> 666, -O 3 590 -> 594, -O 4 and
-K SPEED 550 -> 554, -K SIZE 625 -> 629 (DMA_change_BAP,
DMA_change_BAP_restart, DMA_restart, tftps_eventlistener). -O 0 is
unchanged, no losses.
Open: SDOmGR falls back at -O 1 and -O 3, but its first pass is far from
gold (other CSE, other parameter registers), so the fallback fix alone
would not make it exact. ag73_z z1, z5: gold gives `.cv` RW0 and u RW1,
ours the other way. InitDAM_ch: gold puts the named pointer in RW0 and
the stand-in in RW1; the rule is not clear from ag73_i, ag73_j.
ag73_b b3, b4, ag73_e e2 (a count copied to a temporary first, p in RW1)
and ag73_d (volatile member op= forms) are still open. The ag68_j n1, n2
lead has no such functions (only p1-p5). Other fallback causes left:
"MOVL RLn, A overwrites a held register" (a long temporary in RL3 over
an address temporary in RW6, na79074 f1), "overwrites a pending
RW4/RW5", "RW4/RW5 live over CALLP MODW", "a register set over a live
local".
## -O 1 SendCanBuf: a member hoisted from a pure loop, a member store forwarded in RW4, the stepped pointer's place (2027-01-01, agent 75, probes pa75 ag75_*)

Lead 1 (ext SendCanBuf, SendCanBuf_R, and so CanSendMsg, CanSendMsg_R
at -O 1). Gold probes: ag75_a (a copy of the function), ag75_g (hoists),
ag75_b, ag75_k, ag75_m, ag75_z (byte counter against word), ag75_t
(counter against a stand-in across a call).
- NOLHMPURE (opt.rs loop_hoist_x cand): below -O 3 a member of a struct
  whose address escapes is still hoisted from a loop that calls nothing
  and stores only to plain variables or through `&x`-rooted addresses
  (ag75_g g2, g4, g5; not g6). Volatile members are not.
- NOLHUNDERADDR: a member or element under `&` is neither a hoist key nor
  replaced by `.lh` (only what its address reads is). Without it
  `*(&msg.rtr + 1) = 2` became a store into `.lh` and the hoisted
  `msg.len` was stale: wrong code found by a whole-program probe
  (pa75/own/ag75_wp1.c s9, ag75_wp2.c s10). Also needed with
  NOLHMPURE set: s10 gave wrong output at -O 1 and -O 3 with both flags
  set, so the fault is older than this work. The first version (no key anywhere under `&`) lost
  GetCan0Data and GetCan1Data; looking inside the address fixed that.
- NOLHPMEM (opt.rs cse_lhprev, codegen NOSUBRVN): at -O 1, a member of a
  local struct stored just before a loop (the store ends the previous
  statement, or both arms of an if) and read by `x op= s.m` or
  `g = s.m` is forwarded as a `.cse` in RW4, and the loop's `.lh` is
  copied from it. The loop's init may otherwise set only constants into
  plain locals. Such `.cse` is skipped by NOLHCPFIRST and prefers RW4.
  `len -= .cse` is emitted `MOVW A, RWl; SUBW A, RW4` as in gold.
- NOCNTPX (PX rule): at -O 1 a non-pointer stand-in across a call does
  not go before an integer byte loop counter (ag75_t).
- NOSTEPLH: at -O 1 a stepped pointer stand-in (defined and used in a
  loop) goes before `.lh`.
- NOLIGHTSTEP: at -O 1, when there is one stepped pointer stand-in and
  two or more other named locals or stand-ins, all integer bytes and all
  heavier, it goes after the last of them (ag75_a).
Gains on ext (base 2a76499): -O 1 666 -> 670 (SendCanBuf, SendCanBuf_R,
CanSendMsg, CanSendMsg_R); other levels unchanged (-O 0 846, -O 3 591,
-O 4 551, -K SIZE 626, -K SPEED 551); no losses. Corpus functions
unchanged.
Open: byte counter against word order. Gold puts the word first unless
it is the lightest of the word and the bytes (fitted on the ag75_z, k, m
grids). Our weights do not reach this: a depth-1 byte counter weighs
about 17 in gold against 41 in ours, and no pairwise insertion or
selection fit exists (pa75 fitk.py, fit3.py). -K SIZE SendCanBuf differs
only in register order (gold i RW0, len RW1, buf RW2).
erase/fwait (gold needs a `(long)p & K` CSE in RL2, a store-forwarded
`*p & 8` hoisted to the frame, the parameter in RL0 and the named far
pointers in the frame): not done. receiveMsgHandler (ag75_q q1-q4):
gold keeps `m.cob_id` as a long CSE in the frame when the loop calls,
RL0 with none (q4), fc in RW1, the callee in the frame (-4), `&m` in RW0
across the call (q3). Not done. The MB96F330 SendFifoCanMsg: not tried.

## Coordinator: long masks tested under an explicit cast (NOLXORL), 2027-01-01

- Wrong code, master too and long-standing (bin104 as well): a long `&`,
  `|` or `^` with a known constant under an explicit cast that keeps it a
  long, `((long)(x ^ c)) ? a : b` with `x` a known local, was tested
  without `ORW A`. The mask is done word by word (`XORW`/`SWAPW`), so the
  branch read only the high word's flags. NOLXORT only looked through
  implicit casts and only at a constant on the right. long_mask_left
  (codegen.rs) also sees through integer casts that keep the value long,
  with the constant on either side. Found by narrowgen m22237 f6 (wrong
  at every optimised level in all models). Probe pq237 r2 t9 matches
  Softune; csh70 covers it (master gets 20 of its runs wrong).

## Agent 74: -O 3 ext items, long and arm constants, byte index displacements in loops (2027-01-01, probes pa74 ag74_*)

- NOINVCHO3: the and-chain `continue` inversion (NOINVCHLN) is also done
  at -O 3, -O 4 and -K SPEED (ag74_a a2; ext system.c ltoa).
- NOELLASTNE: at -O 3 and above, when the last statement of an if's then
  arm falls through into a nested if that leaves through its else, that
  statement gets no end label of its own, and its if does not take the
  shared else-last end. This fixes the extra label in _write_MHX_com_R that
  shifted every later label in the file (ag74_n n13).
- NOWIDO3: the widening loop hoist (`.lh`) is done at -O 3 as at -O 1.
  It is not done at -O 4, -K SPEED or -K SIZE (ag62_c f1-f9, ag62_d,
  ag68_y).
- NOSAGUARD: at -O 3, -O 4 and -K SPEED, when the address of a static is
  kept in a `.cse` temporary and the loop test reads it, the rotated
  loop's entry test reads the address itself and the loop's own test
  reads the temporary (ext global.c msDelay).
- NOSTEPCPA: the peephole turns `MOVW RWt, M; INCW/DECW M; MOVW A, RWt;
  MOVW X, A; MOVW A, X` into `MOVW X, RWt; MOVW A, RWt`, skipping any
  debug lines between (ag74_r r2, r3; ext tcp.c tcp_getfreeport, udp.c
  udp_getfreeport at -O 3).
- NOKOPLONG: const_opassign (`x = k; ...; x op= v`) also takes a long
  local. The op may be + | ^ * or &, v must be a long, and v may contain
  no store, no step and no call other than one call at its top. The
  constant takes the local's type, except in a product (ag74_d d3, d4,
  d7, ag74_e e4-e9).
- NOLIMMSGN: a long immediate in an `ADDL`, `SUBL`, `ANDL`, `ORL`, `XORL`
  or `CMPL` is written signed, as gold writes it (`ADDL A, #-3`, not
  `#4294967293`; ag74_u u1-u4, ag74_v v1, v5-v7).
- NOKOPARM: at -O 1, a long `x = k` before an if that does not mention x
  is carried into the first `x op= v` of the if's then arm, provided x is
  not read after the if or in its else. The first store is kept, and the
  arm's new value is not carried on in A (KOPARMK). Above -O 1 both
  stores go (ag74_k k1).
- NOKOPNEST: const_opassign also runs inside if arms, for locals that are
  mentioned nowhere else in the function (ag74_j j1-j4).
- NOLCARM: from -O 1, local_const also runs on an if's arm, for an
  integer local mentioned nowhere else. The local must be set once there
  to a constant, read in a loop of the arm, and read in no statement
  after that loop (ag74_w w1, ag74_x x1-x3, x7, ag74_y y2). Gold keeps
  the store when there is a read after the loop (x5, y3) or after the if
  (x4); this rule leaves those cases alone.
- NOIXLBYTE, NOIXLBADDR, NOIXLBLC, NOIXLCOND: in a loop, `p[x + c]`,
  `p[c + x]` and `p[x - c]`, with p a near byte pointer held in a
  variable, become `(p + x) + c`, so c is a displacement. This applies to
  an element read or written (NOIXLBYTE) and to an address used as a
  value (NOIXLBADDR). It is done again after local_const for a constant
  written as is, though not for a byte local's widened constant
  (NOIXLBLC; ag74_w w1, w2). It covers the loop's test and step as well
  as its body, and this also applies to the scaled NOPXLOOP form
  (NOIXLCOND; ag74_z6 u1, u2, u9). It is not done outside a loop
  (ag74_z5). At -O 3 and above, other than -K SIZE, it is not done for a
  plain variable index, whose unrolled copies fold their constants
  (ag74_z7 rn4-rn6) (ag74_z3 r1-r7, ag74_z4 s3, s5, s7, ag74_z6 u3, u4,
  u6, u7, u9).

Gains on ext, on b4add3b: -O 3 590 -> 596 (conv_dec_R, msDelay, itoa,
ltoa, tcp_getfreeport, udp_getfreeport), -O 4 550 -> 552 and -K SPEED
550 -> 552 (conv_dec_R, msDelay). -O 0, -O 1 and -K SIZE are unchanged.
There are no losses.
Open:
- _write_MHX_com_R still differs at -O 1 in register choice (adr, data,
  crcbyte; allocator work), and ours emits a `BRA` to the loop test that
  gold does not.
- At -O 3 and -K SIZE, gold writes the removed store's line at a new
  label after the if (ag74_k k1).
- A word `x = k` carried into an arm's op= gets coalesced with the value
  in gold (ag74_k k6). Not done.
- Gold folds into both arms (k7) and across an if that returns a value
  (k4).
- The stores that NOLCARM leaves alone (x4, x5, y3) and switch cases (x6)
  are not done.
- `p[i + k]++` in a loop: gold recomputes the address (ag74_z6 u8).
- At -O 3, putdec needs gold's unrolling of a counting loop. ASCIItobin
  and FSMv1 appLED main are label-only drifts of unknown cause.
- msDelay-style loops whose first use of the address is the loop test
  (pa74 p2) are not done.
- Lead 5 (`SUBW A, #-1`) has no ext function that uses it. Lead 4 (the
  real-call `buf[i +- k] = f(x)`) was not investigated.

## Agent 76: fewer register-allocation fallbacks: late far call targets, long compares and folds, scaled sums (2027-01-01, probes pa76 ag76_*)
Fallback counts (functions made as -O 0 code after the HOLD and PLAIN
retries) over 300 generated programs (localgen, arrgen, miscgen,
flowgen, callgen, narrowgen, ptrgen and structgen, 25 each from seed
82001; longgen 82601-82700): -O 1 281 -> 236, -O 3 267 -> 221, -K SIZE
274 -> 228, -O 4 269 -> 223.
- NOFPLATE (codegen call): an indirect far call whose target is not a
  plain variable, with word arguments, is made with the target evaluated
  after the arguments into the first free long pair (`MOVL RL2, A` ...
  `CALLP @RL2`), as gold does, not first into RL0 with the arguments
  kept over it (ag76_a a1-a4, ag76_b b1-b4, b7-b10).
- NOCHKCALLT (bankchk): a call through `@RLn` is a barrier by the
  target's value, not by the register's name, so a renamed RL2 to RL3
  no longer gives "a register given twice".
- NOLCMPVSW (compare_body): a long compare in value context, constant
  on the left, is made with the operands swapped (the constant as the
  immediate), at every level; in a branch gold keeps the constant first
  (ag76_c, ag76_d, ag76_e).  NOLKVALOPT: the value compare's
  load-the-constant-first form is -O 0's only (ag76_f f1-f5, f7).
- NOHIXFIRST (binop_body, -O 1 up): `x*2^n + y*2^m` of words with
  helper-made (MODW, DIVW) factors: the right factor made first, as gold
  does, then the left, each kept in a word register; the left's shift
  through R0 is not over a held register (ag76_h h5, ag76_i i1, i3, i6).
- NOLBKFOLD (binop_body, -O 1 up): a long op whose one operand is a
  widened constant (as local_const leaves a byte or word local) folds
  it to a long immediate, on the right (not for `k - x`), as gold's
  `ADDL A, #98` (ag76_k k1-k11; narrowgen na82391 f0 no longer falls
  back with a pending RW4/RW5).
Ext is unchanged at all six levels (no gains, no losses): the ext
fallbacks are only SDOmGR, whose first pass is far from gold (gold keeps
the row index in the frame, ours recomputes `40*i` per member).
Open: "a register set over a live local" (57 at -O 1: longgen mostly,
ag76_l shows gold keeps more locals in the frame), "MOVSI given twice"
(miscgen mi82151 f0: gold's second copy uses `MOVEA A, @RW2+LI_2`, a
different form, not the RW0 save), MODW/MULL "live over" (localgen
lo82005 f1, no free RW6/RW7), b5/b6 (gold's address temporary in RW4),
h1-h3, h6 (loop hoisting), j3/j4, -K SIZE a1/a2/a4 (the row made first
there, not in gold), pa68 ag68_w c2, c4.

## Coordinator: if-label renumbering past removed lines, 2027-01-01

- Compiler panic, master too (found by agent 76): longgen l82667 at -O 3
  and -O 4, `range start index 205 out of range for slice of length 201`
  in the if's label renumbering (codegen.rs, `self.out[start..]`). Lines
  before the if were taken away while it was made, so `start` passed
  the end. The renumbering only changes the if's own labels (n0..n1), so
  it now starts at `start.min(self.out.len())`. l82667 now compiles and
  runs right in all four models at every level (24/24).
## -O 1 receiveMsgHandler: a member read kept for its statement, a loop-only function pointer in the frame (2027-01-01, agent 77, probes pa77 ag77_*)

Lead 1 from agent 75 (ext canOpenDriver.c receiveMsgHandler, MB96F330
copy). Gold probes: ag77_q (a copy of ag75_q), ag77_q1, q2, q4, ag77_b
(`&m` kept across a loop's call), ag77_c, ag77_d, ag77_f (member reads
kept within a statement), ag77_e and ag77_i (the same through a
pointer).
- NOCMLREAD (opt.rs cse_mread, before cse_xload): in `l = r` or
  `f(r)`, with r pure and its leftmost operand a word or long member of
  a local struct read two or more times in r (never under `&`), the read
  is kept in a new `.cml`, set first: `(.cml = s.m, l = r')`. A long
  `.cml` takes RL0 unless something clashes: the group of `.cml` temps
  for the same member, or a named local whose span contains a def of the
  group. Otherwise it goes in the frame, past the locals (bflast). There
  the store is wrapped in `MOVL RL3, A; ...; MOVL A, RL3`, and the
  reload just after it is dropped. `.cml` is on the NOINNERDEF and
  NOCOMMADEF lists. Its own target's def does not interfere with it.
- NOCMLPTR: the same through a local near pointer, `p->w`. This applies
  only when the pointer is read nowhere else in the function, and the
  read is an operand of the top operator or of a shift under it (not
  `p->w | 7`, e5; not when p is also an index, i2, i4, or used in other
  statements, i1, i5; ext CAN.c can_transmit_0 lost without this).
  Codegen loads the pointer into the kept register itself:
  `MOVW RWn, @RW3+d; MOVW A, @RWn+o; MOVW RWn, A` (e1, e3).
- NOCMLR0: a `.cml` defined in a statement that shifts through R0 takes
  the low registers, RW0 first, not RW4/RW5 (e1, e3). e2 and e4 keep RW4.
- NOCSEATEST (opt.rs insert_first): cse_addrs' kept address is set in
  the test of an if or while that mentions it. For a while this is
  done at -O 1 and -K SIZE only. At -O 3 gold makes the address
  again at each test (ag77_b b2).
- NOKFNLOOP (opt.rs kfn, CT_LFR): at -O 1 and -K SIZE, a kept function
  pointer used only inside loops is left in the frame. The null test
  compares against its slot, `CMPL A, @RW3+-4` (codegen NOCMPLSETR
  widened).
- NOPDEAREG (opt.rs param_direct): `MOVEA RWn, @...` counts as leaving
  A dead, for the stray `MOVW A, RWn` after a parameter's load (lead 5).
Gains on ext (base 9df1007): -O 1 673 -> 674 and -K SIZE 630 -> 631
(receiveMsgHandler, MB96F330). Other levels unchanged (-O 0 846, -O 3
595, -O 4 555, -K SPEED 555). No losses. Corpus functions unchanged.
A rule (NOR0SET4, no RW4/RW5 for a named local set in an R0-shift
statement) was tried and dropped: it lost puthex, conv_hex and others.
Open: the MB90F591 receiveMsgHandler copy differs only in
f_can_receive's parameter records (that function's own allocation). q3
(`&m` in RW0 across the call with fc) and q4 (fc RW4 against gold RW0)
still differ, and so do b7, b8 and the c/f cases. Gold gives no home to
a local used only by the next statements (the ag26 case): ours emits the
next `._LINE` early and drops a ZEXT in merged `gg = fc`. e4
(`p->w * 3 + p->w`, gold `MOVW RW4, @RW4+6`) is not done. Leads 2
(erase), 3 (byte counter weights) and 4 (SendFifoCanMsg) were not tried.
## Agent 78: -O 3 down-counting unroll, loop-tail switch labels, a wrong-code exit label (2027-01-01, probes pa78 ag78_*)

- At -O 3 and above, `for (v = a; v > b; v--)` (also `v -= 1` and
  `v >= 1`) with a word local v, a local or parameter a and a bound b of
  0 or a word local is unrolled like the variable-count up loops. The
  count is a or a - b. The first test is rebuilt from the init and the
  bound, and the copies step v down (NOFVDOWN; ag78_a a1-a10). The
  parameter stand-in counts the reads in that test (NODNGUARD) and stays
  live up to it (NODNLIVE). This gains putdec.
- In unrolled copies, a byte pointer `p + (v +- q)` folds to
  `(p + v) + (q + off)`. Word elements still step per copy, and this is
  done for near data pointers only (a far sum gave illegal addressing
  in COMPACT and LARGE) (NOFVIXK; ag78_c c1-c9). This gains ASCIItobin.
- A `?:` used as a statement whose test reads a bit-field keeps its
  branch label (NOQBFKEEP; ag78_e e1, ag78_d d3).
- The NOBRKEND end label applies only when the arm is an else chain that
  ends in a bare break (NOBECHAIN; keeps r1001 -O 3 identical).
- Inside a loop, an inlined body that has a branch takes one more label
  number (NOILBUSY; ag78_r1, r3, r4, r8, ag78_q1, q2; dio.c main at
  -O 3 does not, because its call body has no branch).
- A switch that is a loop body's last statement, or the last statement of
  an arm at the end of one (do loops too), with its last arm left by a
  break: its none label is not numbered (NOLNDTAIL; ag78_s6, s7, s9,
  s10, s14, s26, s28, s29; not s21, s25, s27). This and NOILBUSY gain
  FSMv1 appLED and main.
- Wrong code at -O 3 and above, late pass: if both arms of an if left the
  function and the if was made the exit's place (as_exit) but code
  followed it (a switch's case with `return` in both arms, then `break;`,
  then a final `return`), the exit label was placed in the middle. Every
  return then fell into the final return's code. For example, uart.c
  getch always returned 255. The label is now dropped there when
  instructions follow it, and only the one at the function's end is kept
  (NOEXITMID; ag78_w w1, ag78_w2 x1-x3, x5). getch still differs from gold
  in code.

Gains on ext, on e33dabf: -O 3 601 -> 605, -O 4 557 -> 561 and -K SPEED
557 -> 561 (putdec, ASCIItobin, appLED, main in FSMv1 appLED.c). -O 0
846, -O 1 673 and -K SIZE 630 are unchanged. There are no losses.
Open:
- Register order in down loops (ag78_a a2, ag78_c8: i in RW5 and s in RW6
  in gold) is allocator work.
- A constant long argument evaluated before a nested call into RL3
  (ag78_d d2), some `?:` statement forms (ag78_e e2, e4, e5, e7), and a
  loop-invariant `_D+8` hoisted into RW5 by gold (ag78_s17) are not done.
- Leads 3, 4 and 6 from agent 74 (the removed store's line, `x = k ... x
  op= v` carried into arms, `p[i + k]++` recomputed) were not reached.
  _write_MHX_com_R at -O 1 is left as allocator work.
- Label-only drifts remain in ag78_r2, r5, r7 and ag78_s30, s11.
- csh71 panics at -O 3 and -O 4 (codegen.rs if-label remap, `out[start..]`
  out of range). This predates this work: the main checkout binary panics
  too, with every flag here set.

## Agent 79: a volatile bit-field reread, widened long operands, long shifts through an address (2027-01-01, probes pa79 ag79_*)

- NOBFVOLRD (store_bitfield/load_unit, every level): **wrong code
  before**. Two stores into bit-fields of one volatile unit
  (`p->cs.bit.a = x; p->cs.bit.b = y` through a volatile pointer) took
  the second read-modify-write's read from A (the peephole's
  reuse_stored_byte), not from memory. The unit's read in a volatile
  bit-field store is now marked like any volatile read, so it is read
  again, as gold does (ag79_v v1, v2, ag79_w w5; ext dma.c InitDAM_ch,
  whose remaining difference is only the RW0/RW1 order).
- NOWIDELR (binop_body, every level): `x + (long expr)` with x a narrower
  integer in memory widened (also by an explicit cast), the right a
  computed long sum, difference, logic op, negation or complement, with
  nothing volatile and no store, step, call or helper on either side:
  the right is made first and kept in RL0, then the left and `OPL A,
  RL0` (ag79_e e3-e5, ag79_f f1-f8, f11; not a shift, f13, nor a
  computed left, f6).
- NOPDRWSYM (opt.rs param_direct): `MOVW A, @RW3+n; MOVW RWm, A` folds to
  `MOVW RWm, @RW3+n` also when a word load from a global comes next,
  then A is loaded (ag79_e e1).
- NOLSHADDR (shift, sz 4, count computed): a long read through a near
  computed address (`ga[k & 3] >> (gc & 15)`, `*p << n`): the address into
  its register first, then the count into RW4, then `MOVL A, @RWn` and
  the shift, at every level, with no RL0 copy (ag79_h s1-s3, s5-s10).
  Not while the target is RW2-RW5.
- NOPDLSHC (opt.rs param_direct): a parameter count loaded into RW4
  for a long `ASRL/LSRL/LSLL A, R0`, the long loaded next, goes through A
  as gold has it (`MOVW A, @RW3+n; MOVW RW4, A`; ag79_t t1, t2, t4, t5).

Ext is unchanged at all six levels (no gains, no losses). Fallbacks
(hold = plain) over the 200 generated and 100 longgen programs of this
agent (seeds 85001-85700): -O 1 230 -> 223, -O 3 219 -> 213, -K SIZE
227 -> 220, -O 4 218 -> 212.

Findings, not implemented:
- InitDAM_ch's RW0/RW1 order (gold: the named pointer RW0, the
  stand-in RW1). In leaf functions, if any allocated variable is
  dereferenced through RW0-RW2, the others take low registers too;
  between two locals the heavier goes first, the later-defined on a tie.
  A stand-in c against a dereferenced local p: p first when K <= T(B),
  T(0) = 1, T(B) = B + 3 for B bit-field stores; ag79_m1, m2, m5 and
  ag79_i1 (c->ch read three times) do not fit, and o5 gives p RW6.
- "a register set over a live local" (47 at -O 1): in ptrgen leaves gold
  keeps r/b/d in the frame; ag79_p p6 shows gold gives RW4/RW5, then
  spills them when RL2 is needed as a long temporary.
- MODW/MULL "live over", "held register", MOVSI twice: the functions that
  fall back (mi85154 f0, lo85020, structgen main) are far from gold for
  other reasons (CSE of scaled indices, copies kept in the frame), so the
  allocation alone would not make them match.
Checks on the final binary: corpus r1001 1659/1659 at four levels,
r955 1734/1734, r967 1875/1875; detext 10: 1025/1025 deterministic;
whole programs right: csh1-71 all, cg 4020/4020, gen 4000/4000, lg
2000/2000, mg 1600/1600, mgd 2000/2000, longgen 57900-57959 960/960.
csh72 (agent 78's NOEXITMID case, added after this base) is wrong at -O 3
and -O 4 here, identically to the base.
## Agent 81: switch exits, `?:` statements, dead stores before loops, index stores, global member hoists (2027-01-01, probes pa81 ag81_*)

New rules, each behind its own flag:
- NOEXITSW: an if/else whose arms both leave the function is not made the
  exit's place inside a switch; gold numbers the exit after the switch's
  none label (ag81_a x1-x4; uart.c getch at -O 3).
- NOFLDNE: a wide bit-field's `--f != 0` test is not kept as a decrement
  test, only `> 0` is (ag81_d). NOFDLEAF: the `.fd` temporary is exempt
  from leaf_r4 like `.ct`. NOBFLAND: the NOCSEIFTBF check looks through
  an `&&` chain to its last test.
- NOQSTMTE: a `?:` statement with effects in both arms is made as an
  if/else; NOQBRKDEAD drops the lines around its jump to the end when
  only lines lie between (ag81_e, ag81_g).
- NOKOPJOIN: at -O 3 and up, `x = k; if (c) x op= v;` carried into the
  arm gets a new label after the if, carrying the store's line (ag81_k
  k1-k3).
- NODOWKNOWN, NOKDEADST: at -O 3, a loop inside a do body whose first
  test is known to pass is not guarded, and a dead constant store to a
  local right before such a loop, whose body sets it first, is dropped
  (ag81_h h1, h2). NOKDEADST needs the first test known to pass: without
  that it dropped `count = 0` before a guarded
  `while (f() > count)` and gave wrong code (caught by ext ser.c main
  before commit).
- NOAWFINRET: AWLEFT_OK ignores the body's final return. NOWH1LN: a
  `while (1)` do loop has no closing line outside the late pass (ag81_j).
- NOIDXST3: the NOT4IDXST `buf[i++] = ch` store form at -O 3 too (ag81_j
  j1-j3, ag81_i i1). NOSYMIXALL: `sym + i` as `MOVEA A, @RWn+sym` above
  -O 1 too (uart.c receive_line).
- NOSINKLC: a constant set that local_const put a constant into (`div =
  (digits - 1) << 2`) is not sunk past a for's setting when the body's
  own statement sets it; plain literal sets still are (ag81_l l1, l10,
  not l2, l3, l9, l11; uart.c putbytehex).
- NOGMEMWH (with NOGMEMST in clobbers): at -O 1 and -O 3 (not -O 4 nor
  -K), a global struct's word or byte member read in a while or do loop
  that calls nothing, stores through no pointer and never stores to that
  struct is kept in a register set before the loop (ag81_n n1, n2,
  n6-n9, not n4, n5; ag81_m; ag78_s17). A store to the same struct
  (ag81_n n3) is left alone, though gold hoists there too.

Gains on ext, against 5a8320d: -O 3 605 -> 608, -O 4 561 -> 564, -K SPEED
561 -> 564 (getch, receive_line, putbytehex in uart.c), -K SIZE 631 -> 632
(receive_line). -O 0 846 and -O 1 674 are unchanged. There are no losses.
Corpus r1001 1659/1659 in all four variants; r955 and r967 unchanged.

Open:
- ag81_k k4-k7 (`x = k` carried across an if that returns a value, word
  coalescing, both arms) are not done.
- At -O 3 the if-to-`?:` form in do loops numbers one or two more late
  labels than gold (ag81_n n1-n9, ag78_s17 label-only). Other O3 do-loop
  shapes (ag81_m m2-m6, ag81_i i3, i5, ag81_j j4, j5, ag81_h h3) differ in
  code.
- ag81_e e5 (D.s25 hoisted into RW4 at -O 1 and -O 3), ag78_d d2, the
  ag74_z6 u8 recompute and the ag78_r/s label drifts were not reached.
- Many remaining small misses are parameter register records (FPARAM),
  which is allocator work.

## Agent 82: leaf register order against a dereferenced local, long operand orders (2027-01-01, probes pa82 ag82_*)

- NOLXPORD (opt.rs allocate_w0 order): in a leaf without loops, a near
  pointer stand-in against a named near pointer local (w >= 3, neither
  across a call) goes first only when w(stand-in) >= w(local) + B + 4,
  B the local's stores of non-constant values into bit-fields through
  it; otherwise the local goes first (ag82_m, ag82_x; ext dma.c
  InitDAM_ch).
- NOLD0LOW (allocate_w0 lists): in such a leaf, when a variable is
  dereferenced through RW0-RW2 and every allocated one is a word
  integer or pointer (stand-in or named local, at most three with
  w >= 3), the others take low registers too: w >= 3 [0,1,2,6,7],
  else [0,1,4,5,2,6,7] (ag82_m, ag82_v, ag82_w).
- NOBFRMWCP (NORMWCOPY): a line holding a bit-field store makes no
  `MOVW RW4, RWn` copy for its OR (InitDAM_ch).
- NOSHCNTLO, NOSHCNTU (NOSHCNT4): the shift-count copy is also folded
  from RW0-RW2 when nothing after it branches or reads the register;
  a register left unused is dropped from the PUSHW list (fifo_pull_*).
- NOLMULRL0 (long `*`): the side that calls a helper is kept in RL0 when
  the other is a long sum, difference or logic op with a computed right
  (ag82_r r5, r6).
- NOLRT4LF (long binop at rt 4): left into RL2, right made, `OPL A, RL2`;
  a difference puts the right in RL3, `MOVL A, RL2; SUBL A, RL3`. Not
  for a difference when the function keeps more than one register
  variable or any in RW6/RW7, nor a long read through a computed
  address on the right (these fell back: l88602 f1, l88636 f1).
- NOLMULBOTH (long `*`, -O 1 and -O 3): both sides computed, the right a
  memory operand with a constant: the left first (ag82_r2 b1-b3); at -K
  SIZE and -O 4 gold makes a sum or difference on the right first (b3).
Ext gains: -O 1 +1, -O 3 +5, -O 4 +5, -K SIZE +5, -K SPEED +5 (InitDAM_ch,
fifo_pull_uint8/16 and their _nocheck forms), no losses.
Fallbacks (hold = plain) over 200 generated and 100 longgen programs
(seeds 88001-88700): -O 1 246 -> 239, -O 3 230 -> 223, -K SIZE
239 -> 232, -O 4 225 -> 218.

Findings, not implemented:
- ag82_o o5 (gold gives p RW6), ag82_x x3 (gold reuses a dead p's RW1
  for a temporary), ag82_u f1_0.
- ptrgen "a register set over a live local": gold's order for five named
  locals is a RW0, b RW1, c RW4, d RW5, e RW7 (ag82_q), far from ours
  before any spill; the fallbacks on these seeds are not from ptrgen.
- SDOmGR/setODentry: gold keeps `bSubindex*6` in RW2 across if-returns
  (global CSE of scaled indices) and, in leaves, `i*6` in RW4 with
  `XCHW RW4, RW3` (ag82_s).
- ag82_r r1, r2 (long pending RL2 cases) still differ.
Checks on the final binary: corpus r1001 1659/1659 at four levels,
r955 1734/1734, r967 1875/1875; detext 10: 1025/1025 deterministic;
whole programs right: csh1-72 1440/1440, cg 4020/4020, gen 4000/4000,
lg 2000/2000, mg 1600/1600, mgd 2000/2000, longgen 58200-58259 960/960.

## Register weights 1 + 3 per loop level at -O 1 and -K SIZE; MB96F330 SendFifoCanMsg (2027-01-01, agent 80, probes pa80 ag80_*)
- NOLINW (opt.rs lin_w, lw): at -O 1 and -K SIZE a reference weighs
  1 + 3 * depth (1, 4, 7), whatever the trip count, not ten times over
  per level (ag80_x, ag80_q, ag80_jj, ag80_w, ag80_y). -O 3 and up keep
  the old weights: with the new ones ext pdo.c sendPDOrequest, global.c
  conv_dec_R and ser.c main are lost there.
- Rules retuned for the new weights (each active only with them):
  - NODHLOOP: a step, or a setting from itself and a constant, inside a
    loop weighs a full read and set (corpus bus.c bus_cksum).
  - NOLOOPTIE: for named locals still tied, the one with more of its
    references in loops first, a used post-step counting half again
    (ag80_x, ag80_w, pa63 ag63_f, ag63_r, ag63_c).
  - NOLSACR, NOLSMARG (NOLIGHTSTEP): the stepped pointer stand-in goes
    after the bytes only if it is live across a call (pa75 ag75_b b7),
    and only if each byte outweighs it by more than 13 (a stand-in) or 10
    (a named local) (ag80_m, pa75 ag75_p, ag75_k).
  - NOSTLLIN (NOSTLOOPW): a quarter off the loop read, not seven tenths
    (pa58 ag58_d, pa60 ag60_a, ag60_g; corpus iic.c iic_level_update).
  - NOLHCPK (NOLHSRCW): the source and its named local must outweigh the
    copy twice over. This is fitted on corpus af.c alone (af_store_freq
    moves, af_demote_freq does not).
  - NOHROWW: a statement that sets a `.lh` does not count its reads
    toward the weights of what it reads.
  - NOSLHPOST: a single stepped pointer stand-in ranked after a `.lh`
    moves up past lighter entries to just before it (O1 only).
- NOSTNL2: a parameter's stand-in across a call weighs 2 less against a
  named local across a call (ag80_c, ag80_d, ag80_e: the stand-in goes
  first only when it leads by 4). Outside loops only, except at -K SIZE.
- NOBWCALL (NOTOPBW): a byte set from a call that is passed the word
  does not count as set from it.
- NOFLDACR (FLD_T): a FLD temporary live across a call is not put
  first. It goes just ahead of the first stand-in ranked before it.
- NOVIXHI (codegen vol_ix_rmw): member offset 0 from an index kept in
  RW4-RW7 takes `MOVW A, #sym; ADDW A, RWn` (no `@RWn+disp16` form).
- NOVCIXR, NOVCOL4 (codegen NOVOLCOL): an element at a row kept in a
  low register loads with `MOVW RWr0, @RWr+sym`. At -O 4 and -K SIZE the
  column is scaled first, into r0.
Gains on ext (base ea5448d): -O 1 674 -> 677 (InitCanFifoBuf,
SendFifoCanMsg, ip_construct_cs), -O 3 601 -> 603, -O 4 and -K SPEED
557 -> 559 (InitCanFifoBuf, SendFifoCanMsg), -K SIZE 631 -> 637 (also
Getch2, build_cmd_b_R, ip_check_cs, ip_construct_cs). -O 0 846
unchanged. No losses. Corpus functions unchanged at every variant.
Open: erase (gold keeps a far pointer in RL0 and a long in RL2 across
statements, with a store-forwarded hoist), CAN_ReceiveMessage, the
MB90F591 receiveMsgHandler copy, agent 77's q3, q4 and e4, and the
linear weights at -O 3 and -O 4 (4 losses each). Probes ag80_m m640,
ag75_k k54 (a word stand-in before a heavier byte) still differ. The
new NOLHCPK and NOSTLLIN factors rest on few cases (depth 2 unprobed).

## Agent 84: register weights 1 + 3 per loop level at -O 3, -O 4 and -K SPEED (2027-01-01, probes pa84 ag84_*)
The weights agent 80 turned on at -O 1 and -K SIZE are now on at every
level from -O 1 up (NOO3LW). These rules are retuned for them:
- NOPRETW: -O 3, -O 4 and -K SPEED rotate a loop and test once before
  it, so a loop's test counts once more at the depth outside the loop
  (ag84_c, ag84_d). It does not count when every value reaching the loop
  is one constant (the first test folds), or when the variable is set on
  a straight way into the loop. Not at -K SIZE, which jumps to the test.
- NOSTNLLP: the stand-in's 2 against a named local across a call holds
  in loops too, when both are in loops (ag84_d g00-g45: the stand-in
  goes first only when it leads by 4; ag84_k t22-t44 for one in and one
  out of a loop).
- NOFAX3: at -O 3 and up the NOFAXARG case covers loops two deep.
- NOPSMO3: at -O 3 and up, a pointer stand-in read in a loop two deep
  keeps the x3 pointer weight even across a call (NOPSMULAC stays for
  the rest).
- NOEXITLW: the NOEXITARM case now applies from -O 3 up too (corpus).
- NOZXHW (-O 3 only): a word local only read in loops to be widened to
  a long for a comparison, never set in a loop, weighs as if read
  outside the loop. Gold -O 3 hoists that widening (ag84_e h1-h6); we
  do not hoist it yet.
- NOCOPYLIN (COPY_W): with these weights a copy's source gets no extra
  weight from the copy (ag84_i c1-c10, d1-d10, ag84_j e1-e7 at -O 1,
  -O 3 and -K SIZE; the old bonus used the 10-per-level factor).
Gains on ext (base a5300f4): -O 3 615 -> 618 (putch_, puts_count,
ip_construct_cs), -O 4 and -K SPEED 571 -> 580 (these three, plus
build_cmd_b_R, ServiceBootloadUpd, InitNDD, ip_check_cs, itoa, ltoa).
-O 0 846, -O 1 678 and -K SIZE 643 are unchanged. Nothing is lost.
Corpus functions are unchanged at every variant.
Open: ag84_l shows gold putting the stand-in first at a lead of 3 in
some cases (O1 w1_6, w2_13; O3 w1_10, w2_17), and a different order for
three locals with equal weight from E=22 up. Probes ag80_m m640 and
ag75_k k54 still differ. NOSTLLIN at loop depth 2 is still unprobed:
in the ag84_k u series the stand-in never got a register. Gold -O 3
loop-invariant hoisting (the widening above) is not implemented.
## Block fills, kept global sums and parameter test reads, unsigned below zero (2027-01-01, agent 85, probes pa85 ag85_*)
- NOBLKARGS (codegen nodes_est): a call weighs 2 and its arguments'
  own weights. A constant weighs 0 and a string 1. A conversion weighs 1
  where a cast changes an integer's size or signedness, or makes an
  integer a pointer, but not over a plain non-volatile variable (unsigned
  short to unsigned int is free). `x++` as an argument weighs 5 for a
  byte (4 pre-stepped) and 3 for a word or pointer. `v = call()` weighs 1
  and the call, plus 1 for a conversion (ag85_d1 to d110, whose gold
  results are in the .res files).
- NOBLKDUP: the statement that fills a block (past 255 nodes) has its
  `._LINE` again after its code (ext dma.c DrawDMAStatus, ip.c
  ip_check_cs). NOBLKKDUP: at -K SIZE the fill is counted as at -O 4
  and takes no label. The 128-statement line (block_line_128) does not
  count the repeated line, and the two give one line when they fall on
  the same statement (ag85_n130).
- NOGSUMST (opt.rs cse_gsumst): `if (... g + x ...) return ...; g += x;`,
  where g is a non-volatile word global and x a word local, not addressed.
  The test's first `g + x` is surely evaluated, and it is kept as `.gsm`.
  The step stores `.gsm`, and reads of g in the next statement (plain, so
  nothing called or stored) use it too. At -O 3 and up, the kept
  unsigned sum `< 0` is dropped from the test. `.gsm` goes before a
  `.pk` it is added to (ag85_b b1 b2, ext dynamicmem.c sbrk).
- NOIFPKEEP (opt.rs cse_ifpkeep): a word parameter, not addressed and
  read surely in an exiting if's test as an operand beside a non-constant,
  is kept as `.pk` up to the next statement that reads it. Only plain
  statements with no stores through pointers and no writes to it may come
  between. A bare `return p` does not count. As a right operand it is set
  first, `(.pk = p, l op .pk)`, so the operand order stays. The kept load
  is not rewritten by param_direct (the `pkset` marker). When A holds a
  value while the parameter loads, A is not saved for it (ag85_r r1 r4,
  ag85_u u6, ag85_q c6 c7, ag85_t t2; not ag85_u u1 u2 u4, ag85_r r2 r3).
  It is on at every level from -O 1. The -O 3 probes match too.
- NOBELOW0 (codegen, -O 3 and up): `a || u < 0`, where u is an unsigned
  non-volatile variable, tests only `a`. A sum stays (ag85_x, ag85_y
  y1-y5; not y2).
- `.gsm` and `.pk` are in the NOINNERDEF list.
Gains on ext (base a5300f4): -O 1 678 -> 681 (DrawDMAStatus,
ip_check_cs, sbrk), -O 3 615 -> 617, -O 4 and -K SPEED 571 -> 573, -K
SIZE 643 -> 645 (DrawDMAStatus, sbrk). -O 0 846 unchanged. No losses.
Corpus functions unchanged at every variant.
Open: the two-line -O 1 misses (getODentry, Send_Pkt, udp_close,
CAN2_SendMessage, fwait, https_findfile) are only the next function's
parameter records. setODentry needs the allocator to rank the `.cse`
`bSubindex*6` above the dwSize stand-in. ag85_b b3 (a sum kept in a test
with no step) and ag85_t t1 (RW4/RW5 order) still differ, as do ag85_u u3
and ag85_y y6 (these two already differed at base). erase,
CAN_ReceiveMessage and receiveMsgHandler were not reached.

## Agent 87: -K SIZE leaf orders, join reloads, element member offsets, kept test sums, stores sunk into returning arms (2027-01-01, probes pa87 ag87_*)
- NOKLEAFNL (opt.rs leafnl_lvl): NOLEAFNLPS holds at -K SIZE too (ext
  util.c ctobits, p8 qh). NOKPSWALK: so does NOPSWALK (p8 qs, qt).
- NOLNLTEST: the NOLEAFNLPS named local must be a word read in a loop's
  test, not a byte counter nor a word only counted (ag87_f f1, f2, f7, f8
  at -O 1 and -K SIZE; ext bootloader.c _strlen at -K SIZE).
- NOLABPST (opt.rs, beside NOKEEPRLGP): a `?:` value stored to a register
  at the join's label and then stored through a pointer register keeps A;
  the reload is kept only after a call's arguments are dropped (ag87_d d4,
  d6, ag87_c c3; ctobits at -K SIZE). A global's store keeps it (d1, d5).
- NOMEMDSE4 (global_dse): a plain member's overwritten store goes at -O 4,
  -K SIZE and -K SPEED too; bit fields stay -O 3 and below (ag87_g; ext
  NDD21.c InitNDD21).
- NOELEMM0 (parse.rs decay): an element's member at offset 0, the element
  reached by a pointer sum ending in a member's offset, is the sum itself,
  so NOGADDR sums `g.a[i].m[j]` as `&g + ((i * n + off) + j)` (ag87_i i1,
  i4, i5, i7; not a plain array's element, corpus af.c; not at -O 0).
  NOGAIO: NOGADDR takes I/O objects too (ag87_h h1, h4; ext CAN.c
  GetCan0Data, GetCan1Data at -K SIZE).
- NOGSUMT (cse_gsumst): with no step after it, a global's sum read twice
  in an exiting if's test is kept as `.gsm` for the test and for the next
  plain statement. The first must be sure within its operand of a flat
  `||` or `&&` chain. Its reads of the parameter are not added back
  (ag85_b b3, ag87_l l1-l5). NOGSMARITH: the setting counts as the sum
  for the chain's line and label (ag87_l l4).
- NOSRCPK: a `.pk` goes before the stand-in it copies (ag85_t t1: `.pk`
  RW4, the stand-in RW5).
- NOSINKRET (sink_to_else, -O 3 and up): `g = e; if (c) { ..; return; }
  ..; g = f;`, g a global, c not `&&` or `||` and writing nothing, the arm
  straight, the statements after the if plain, reading no memory through
  pointers and calling nothing: the store moves to the arm's top with no
  line of its own (after a bare return's line) (ag85_q c8, ag87_m m1-m4, m6,
  ag87_n; not n1, n4, n6, n7).
Gains on ext (base 285b5ae): -K SIZE 645 -> 651 (ctobits, GetCan0Data,
GetCan1Data, InitNDD21, and the records of HexToBinD and SetupCAN), -O 4
and -K SPEED 582 -> 583 (InitNDD21). -O 0 846, -O 1 681, -O 3 621 are
unchanged. Nothing is lost. Corpus functions unchanged at every variant.
Open: erase, CAN_ReceiveMessage, receiveMsgHandler and setODentry (a
probe copy of setODentry does not reproduce gold's frame choice for
ptrTable). bufsearch keeps `position` in RW4 across two statements and
jumps past the for's line; tcp.c's labels drift from process_tcp_in.
-O 3 and -K SIZE fold `t > k1 && t != k2` over a kept unsigned sum when
k2 <= k1 (ag87_l l2). ag87_f f3-f6 and ag87_b still differ (register
order with byte counters).
## Agent 83: empty ifs' lines, block fill by calls, dead loops at -O 4, sinks in loops (2027-01-01, probes pa83 ag83_*)

- NOEHNORET: an empty `if`'s set-aside lines stay where they are when
  nothing (no label, no branch) follows and the function has no return
  statement at all (ag83_y3 z6, z7; with `return;` they move, ag83_y4 n4).
  A bit-field's or an I/O object's empty if (eif_late) is now set aside as
  a plain one when the function has a return, or in -O 3's late pass
  (ag83_y2 y5-y7, ag83_y3 z3; ext Slugebn.c tem).
- NOEHLOOP: outside the late pass, a loop's top label next (a label only
  jumped to from below), or a loop's entry jump: the lines stay in place
  rather than moving before it or being dropped (ag83_y5 x1, x2, ag83_y
  y1, ag83_y4 n5).
- NOEHLTOP: in the late pass, the lines go ahead of the loop's own line
  given just before its top label (ag83_y6 t1; Slugebn.c tem).
- NODLNOLATE: at -O 4 and -K SPEED, a late function whose loops deadloop
  drops entirely takes no label numbers in its late pass (ag83_c1 clok;
  Slugebn.c chek_tem and tem).
- NOBLKCALL: for the 255-node block fill, a call whose arguments are all
  names, constants, strings or named addresses (maybe cast) counts two
  plus its arguments' own nodes, a widening cast one more and a string
  one (ag83_nt1-t9, nu1-u7; calls with pointer reads or steps keep the
  old count, nv1, nv3, nv5; ip.c ip_construct_cs).
- NOBLKDUP: with -g, the statement that fills the block has its line
  given again after its code (dma.c DrawDMAStatus, ag83_dm, dna, dnd).
  NOKSFILL: at -K SIZE the fill is counted so too, for that line only; no
  label number is taken there.
- NOKOPIFRV: `x = k; if (c) return K; ...; x op= v`: an if that returns a
  constant is passed too; at -O 1 the local keeps its register
  (ag83_kk = ag74_k k4, ag83_kr r1-r3).
- NOXJRLNAR: cross_jump keeps the reload of a word register that is
  stored narrowed next (the NORLNARB mark) (ag83_r r2-r5, ag83_e c7).
- NOSINKEARM: `x = e; if (c) {..; x = f;} else {..}` with x set in the
  then arm before any use: the store is sunk into the else arm (ag83_a
  a1-a4, a6-a8, a11, a12; ag81_m m2, m3).
- NOLELOOP: at -O 3, LATE_ELSE elses inside loops are counted once at the
  start of the late pass, not in place (ag83_e, mml, bml probes).
- NOINLND: a switch's last statement a break or continue inside a loop:
  its "none" label is not numbered (ag83_f p2, p3, p6, q4-q6, s1, s2,
  s5, s6). NOANDXSAME: the and2 step join is not made when the right
  test reads only what the left reads (ag83_h m2, k2-k4, l2).
- NOBRMWX: at -O 1 and up (not far data), `p[i] op= k` and `p[i]++` on a
  byte element are done as a word operation and narrowed (ag83_w, v,
  u8d probes). Not for subtraction at -K SIZE.

Gains on ext against 24610e8: -O 1 674 -> 675, -O 3 608 -> 610, -O 4 564
-> 567, -K SIZE 632 -> 633, -K SPEED 564 -> 567 (dma.c DrawDMAStatus,
Slugebn.c tem, chek_tem). -O 0 846 is unchanged. There are no losses.
Corpus r1001 1659/1659 in all four variants; r955 and r967 unchanged.

Open:
- ag83_y5 x4, ag83_y4 n2 (a store sunk into an arm at -O 3) and
  ag36_af f2-f12 still differ. Calls with a widened `k++` argument
  (ag83_nv2, v4, v6) do not follow either node count.
- `for` loops over a variable count that gold unrolls (ag83_h h1, h3,
  l5), the bootloader `while (x >= 10) x -= 10` loops gold turns into a
  DIVUL trip count at -O 4, ag81_m m6, and ag83_r r1 (the `?:` value kept
  in the frame) are not done.
- ag78_d d2 differs only in register naming. u8/u8b/u8c, v2, w4 and v8
  need allocator work, as do most remaining small ext misses (FPARAM).

### Coordinator: agent 83 merged over agent 85's block fills

Agent 83 (base 24610e8) and agent 85 (in master) both fixed DrawDMAStatus's
repeated `._LINE` and both recounted a call's block-fill nodes. On merging,
agent 85's versions (NOBLKARGS, NOBLKDUP, NOBLKKDUP) were kept and agent 83's
(its NOBLKDUP, NOKSFILL, the call count under NOBLKCALL and the string
address's count) left out. Agent 83's other rules are as in its entry.

## Agent 86: -O 3 while widening hoists, -O 4 summed unrolled steps, member DSE at -O 4 (2027-01-01, probes pa86 ag86_*)

- NOWIDWO3: the NOWIDWH hoist of a word local's widening to a long out
  of a while loop now runs at -O 3 too (not -K SIZE; do loops as at
  -O 1). NOWO3KEEP keeps the widened local in its register (the value
  copied before the widening), NOWO3LINE gives the loop's line before
  the hoisted widening, NOWO3FOR puts the hoist after the rotated
  guard (the loop made as a for). NOWO3INNER and NOWH1INNER allow a
  hoist out of a loop holding inner loops, the widenings the inner loops
  make excluded (ag84_e h1, h4, h6; ag86_a, ag86_b3).
- NOFWDDLH: a declaration without an initialiser just before a `.lh`
  setting is not forwarded into (ag86_b b3 at -O 1).
- NOMIDIFLN: a function's body ending in an if gives no mid line after
  the if's statement (ag86_w, ag86_w2; ext ServiceBootloadUpd).
- NOUCTIE: at equal weight a named local goes before an unrolled loop's
  counter (ag86_k k3, ag86_k2 m1).
- NOMEMDSE4: the NOGDSEMEM first-store removal of a plain member of a
  global struct runs at -O 4 and -K too (bit fields stay below -O 4;
  ext InitNDD21 `Ndd.Timer = 0` twice; ag86_ds).
- NOO4WSUB: the while unrolled by a counted subtraction (NOSUBUNR) is made
  at -O 4 too. There the original sums the copies' steps of the counted
  variable: each copy keeps only the step's line, the last copy's step
  is eight steps. NOUNRGSUM does the same for a global word or long that
  is the only global stepped, stepped by constants only and named
  nowhere else in the body, with no call, pointer access or volatile
  access there (ag86_u, ag86_u2, ag86_u3: two globals stepped, a store
  through a pointer or the global read stop it). NOSTEPW4 leaves the
  summed steps out of the register weights (gold then gives the counter
  the long register, ag86_u l1).
Gains on ext (base 4ae4df1): -O 1 678 -> 679 and -O 3 618 -> 619
(ServiceBootloadUpd), -K SIZE 643 -> 645 (ServiceBootloadUpd,
InitNDD21), -O 4 and -K SPEED 580 -> 596 (InitNDD21, bootloader.c
OstatokDiv10, Div10 and the functions after them, which had label
drift). -O 0 is 846. Nothing is lost at any level.
Open: gold at -O 4 sums a lone global's steps in unrolled for loops too
(ag86_u2 f1, f2, ag86_u3 v7, v8, v10); not made. At -O 4 gold puts an
unrolled while's counter in RW5 when RW4 holds the DIVUW divisor (ag86_u
w1, u4, ag86_u2 f5); ours uses RW0. Gold -O 1/-O 3 hoists the int
promotion of a byte parameter read in a loop (call arguments, b + 1,
an index), not for comparisons. Gold sinks constant inits past other
statements to a loop's preheader at -O 3 (ag86_k, ag86_k2 m5, m7).
proceedPDO/sendSDO's entry test shape follows where the bank load goes
against an init (ag86_g3 g10). ag86_e h2, h3, h5 still differ.

### Coordinator: -O 4 summed steps only for a straight body (NOO4WBR)

Agent 86's NOO4WSUB summed the counted variable's steps in every -O 4
unrolled while. That lost a mod-corpus -O 4/-K SPEED function whose
`while (h > 0) { ...if...; h--; }` body branches. Gold probe
pq300 p.c at -O 4: `while (x > 0) { g++; x--; }` is summed (p1), but the
same loop with an if in its body is not (p2, p3). The counted variable is
now summed only when every statement of the body is a plain expression.
Still open: subtract-counted loops with an if in the body (p4, p5) differ
from gold with or without this rule.

## Agent 88: bufsearch, in-chain known conditions (probes pa88 ag88_*)

- NOCAKEEP (opt.rs cse_ptrkeep, codegen.rs allocation retry): a near
  pointer stepped by a word local (`t += p`, or NOFOLDPTR's `t = s + p`)
  with the local copied into another within three statements (`r = p`,
  only plain stores to other locals between) loads the local once into a
  `.cak` temporary for both. It is kept only when the local has no
  register and the copy's target has one; the temporary takes RW4 first
  when no call crosses it. `.cak` is in the NOINNERDEF list (ag88_f f1,
  f3, f7, f9; not f2, f5, f6, f8; ext system.c bufsearch).
- NOSJINNER (rotated_loop_in): under NOSJRET, when the else arm of the
  loop's last if ends in an if of its own whose then-arm does not leave,
  that inner if's end joins the step. It goes after the outer end's
  closing line and the loop's line (ag88_d d2, ag88_e e1-e4, e6-e8).
- NOINVJJ (invert_over): a branch to a label that is only a jump on,
  with a line between and no jump back past it, is left as it is
  (ag88_k k2, k3, ag88_h h1, h4, h5).
- NOKCWITHIN (known_conds kc_sub): what a chain's first part says is
  used for a later part only for a byte variable, and only against the
  same constant or once its value is known (`x != 4 || (x == 4 && ..)`).
  Gold tests a word again, and a byte against another constant (`g > 1024
  && g != 9`). A part decided right under the test's root gets no line of
  its own (ag88_m m1-m13, ag88_n, ag88_l l3; corpus clk.c, cd.c at -O 3
  and -K SIZE).
- NOGSMIMPL (cse_gsumst, -O 3 and up, -K SIZE): in a flat `&&` chain, a
  later test of the kept sum against a constant that an earlier test
  passing already decides true is dropped. It gets no line of its own
  but still spends a label number (GSM_IMPL) (ag88_l l1, l5, l7, l8,
  ag87_l l2).
- NOGSMWVC: the NOWVCMP reload is not used for a `.gsm` kept sum, because
  A still holds it (ag88_l l4, l5, l8 at -O 1).
Gains on ext (base c32df5d): -O 1 681 -> 682 and -K SIZE 651 -> 652
(bufsearch). -O 0 846, -O 3 621, -O 4 583 and -K SPEED 583 are unchanged,
with nothing lost. The corpus is unchanged at every variant.
Open: fifo_get_free_size and fifo_pull_uint32_nocheck. Gold evaluates
the left operand before the inlined call, with the callee parameter in
RW5, and keeps `item` in RL3 (ag88_i i1, i2, i4, i5, ag88_s). This needs
inliner and allocator work. tcp.c -K SIZE: process_tcp_in spends two
extra labels in gold before L_314. process_tcp_out differs in its
registers (RW7 vs RW6, RL3 kept for ORL). ag88_e e5 (an inner then-arm
ending in a leaving if keeps its end label apart with its closing line)
and e9 (gold keeps a `return;` line before a following statement).
ag88_k k4 (gold drops a redundant `if (x) return;` at the end of a
function). ag88_n n21 (a word tested again in a nested chain keeps its
line). ag87_f f3-f6 and ag87_b (byte-counter register order).
## Constant tests and loops left by a break, late (2027-01-01, agent 89, probes pa89 ag89_*)

Base 382abeb. The build fix that drops agent 83's second `blk_dup` and
`blk_ks` fields (the same 13 lines as the coordinator's fdb3648) is in
this commit too.

- NOAWCOND: a testless loop left by one break is still made late when
  its body holds a `?:`, or `x = e;` followed by `if (c) {..; x = f;}`
  with no else (aw_set_if) (ag89_n n1, n2, ag89_o o1, o3-o5, ag89_p
  p1-p5, p7, ag81_m m6; not `&&`, o2; not with an else, p6).
- NOAWIFAFT: so too when an if comes after the statement that leaves the
  loop (ag89_v v1-v4, v6, v8, ag89_u u2, u3, u6; not an if before it,
  v5; ext uart.c receive_line_echo).
- NODW1BRK: late, a do loop whose test is always true and that a break
  leaves: the break's label is numbered after the body, as NODOBRKPH's.
  NOENDBRK: so too when the end is numbered after the body (a loop in
  it); that end is numbered only if a jump needs it. NODW1BLN: neither
  gives the do's closing line again after the jump back (ag89_v v1, v3,
  ag89_u u1, u4).
- NOTOPTHRU: a jump threaded to a loop's top, which falls past a line
  into another label, stays on the top (ag89_u u1; ext uart.c
  receive_line_echo, `BLS L_674`).
- NOKLOGKC: at -O 3 and up, NOKCLINE's line and label for a Const leaf
  in a condition are given only for a test that known conditions decided
  (kc_sub) or NOBELOW0's kept sum below zero (their lines in KC_SUBL),
  and never in an `&&` / `||` made only of constants (ag89_s s1-s4,
  ag89_r r3, r4; ext dynamicmem.c sbrk keeps its label).
- NOKENDL: an if whose test is constants only and true, with no else,
  whose arm ends in a label: its own end label stays, named after the
  arm's (ag89_s2, ag89_q q2, q4, ag89_q1, ag89_q2, ag89_r r4, r5).

Gains on ext against 382abeb: -O 3 622 -> 625, -O 4 585 -> 588, -K SPEED
585 -> 588 (appli.c DriverCanOpen, uart.c getkey, scan_line), -K SIZE
651 -> 652 (DriverCanOpen). -O 0 846 and -O 1 681 are unchanged. There
are no losses. Corpus r1001 1659/1659 in all four variants; r955
1734/1734 and r967 1875/1875.

Tried and dropped (no ext gain):
- Unrolling loops with a switch body (gold unrolls them, ag83_h h1, h3):
  line placement in the copies is intricate; per-copy case placeholders
  are needed, since the case_labels map is keyed by the original switch.
- NOKOPARM across a read after the if (ag74_k k5): at -O 1 the arm's
  op= folds as gold's, but the register choice still differs; above -O 1
  the join (NOKOPJOIN) would drop the first store and gold makes it
  again in an else, so it must not be taken there.

Open:
- The other CanOpen appli.c DriverCanOpen (MB96F330) differs in register
  choice only. uart.c receive_line_echo and Inputhex differ in the
  global address's register (allocator); upcase is off by one L_5xxxx
  label because of Inputhex.
- ag89_u u2 late: a dead `ch`'s register reused for an address
  (`MOVEA RW1, @RW1+_buf`) where gold uses RW4.
- For `for (;;)` left by a break, gold gives no `._SYMBOL` for the
  variable the exit tests (ag89_v v8, ag89_n, ag89_o); not done.
- ag89_r r1, r2: dead stores' lines before a constant-folded test.
- ag74_k k6, k7 unchanged.

### Coordinator: allocator panic on a temporary with no span

callgen seed 95193 panicked at -O 1, -O 3, -O 4 and -K SPEED (SMALL and
MEDIUM), "no entry found for key" in the register allocator's temporaries
loop (NOSEGSHIFT and the two sites like it): `segments(q).unwrap_or(vec![
span[q]])` looked `span[q]` up eagerly, even when segments gave an answer,
and a temporary can have segments but no span. The fallback is now lazy,
and a temporary with neither is treated as overlapping nothing. Whole-
program test csh73 (the seed's program).

### Coordinator: NOGSMIMPL's label inside a constants-only chain (NOGSMKLOG)

Agent 88's NOGSMIMPL/NOKCWITHIN give a chain part that earlier parts
decide no line but one label number; agent 89's NOKLOGKC gives nothing to a
constant inside an `&&`/`||` of constants alone. Merged, the two cost ext
appli.c DriverCanOpen a label at -O 3, -O 4, -K SIZE and -K SPEED. The
GSM_IMPL constant now takes no label either when the test's root is a chain
of constants alone. Agent 88's probes ag88_m and ag88_l stay exact at -O 3,
-O 4 and -K SIZE.
### Agent 91: far-data ?: temporaries one slot on, long helper operand order (NOCMPRWND, NOFPOVER)

Wrong code, COMPACT and LARGE at every level (longgen g25866, long-standing,
master too): a long compared with an element through a pointer,
`((c) ? *lp : *lp) <= *lp`, took the "other value first" trial in
compare_body, which made the ?: and then took its code back, but left its
labels and its ?: temporary counted. Every later ?: temporary of the
function was one slot on, and the last a long stored at @RW3+-2, over the
saved frame pointer (the printf format string was then overwritten).
The trial now restores the label count and the temporary index
(NOCMPRWND). As a net under every such plan/emit mismatch, a long at
@RW3+-3..-1 or a word at @RW3+-1 now counts as running out: the function
is made again, and refused if still so (NOFPOVER; with NOCMPRWND set the
program is then right). Reduced case: pa91 own/ag91_farct.c.
Softune's own code is right here; nothing for ORIGINAL-BUGS.

Matching gold at -O 0 (probes pa91 ag91_*):
- far data: a long ?: on the left of a compare with a far element is made
  into its temporary first, then the address, then the temporary read
  (NOFCMPCT; ag91_c).
- a long division or remainder with any computed dividend: the dividend
  first, in RL0, at every level (NODIVLF; ag91_dv, ag91_dw); a near
  element there, and a near element times a computed right: the address
  first, the right into RL2, the element read last (NOLNELEM).
- -O 0 long products: any computed left first, into RL2 (NOLMULO0; ag91_mu).
- a long shifted by a computed count with RW0 holding an element's
  address: the long in RL3, not RL0 (NOSHVR0H; was refused and made the
  last-resort way; ag91_g g1).
- near `*p = ..*p..` of longs over a long helper: no shared pointer, the
  pointer read again after the helper (NOSHRPLH; ag91_h).
Longgen set (40 programs, 203 functions a model and level) exact before
-> after: MEDIUM -O 0 26 -> 35, -O 1 16 -> 18; COMPACT, LARGE -O 0
26 -> 28, -O 1 15 -> 15 (difference lines 27196 -> 15979, 32967 ->
26632, 30239 -> 28312, 47249 -> 45774). Corpus, ext and mod unchanged.
Open: far data, `*lp = x - (c ? y : z)` and the like: gold puts the
pointer in a frame temporary first and reloads it into RL0 after the last
?: (ours keeps it in RL0; the near rule covers only a bare ?:). A &&/||
value on the right of an operation: gold spills a computed left as for a
?:, ours keeps it in a register or runs out (ag91_s, ag91_t9). Far
element stores with a helper on the right (ag91_q q1, ag91_j j1): gold
makes the helper parts first, RL3 the dividend. Which global's bank is
loaded first for a long helper's two globals (ag91_dw e17, e18).
## Agent 90: loop-invariant byte promotions and word sums, rotated-guard and bank-load fixes (2027-01-01, probes pa90 ag90_*)
Base e4490e6. Rules, each with its own flag:
- NOLHBARG (opt.rs loop_hoist_x): at -O 1 and -O 3 (not -K SIZE) a byte
  parameter or local widened to a word as a call argument in a loop is
  hoisted before the loop (key -600). Not in a late function's first
  pass, which runs as -O 1 (new CFG_LEVEL holds the configured level;
  without it proceedSDO's first pass moved getSDOfreeLine's labels).
- NOBIDX2: a byte parameter times 2 (a word index) is hoisted likewise.
- NOBARGWH, NOW2WH: the two above in while and do loops too, when the
  loop has no inner loop and no other hoisted key.
- NOWIDSUM: a word local's or parameter's sum with a constant, widened
  to a long (a long comparison), is hoisted (ag90_he h5 = ag86_e h5,
  ag90_ws); not the value of a plain store, where the word sum is kept
  (ag90_ws s6). NOWHKSUM: a local's word sum with a small constant in a
  while loop likewise (ag90_wk k1-k5). Its keys (-100-k, -200-k) are
  shared with member reads at offsets 98 to 213 (-2-off), so the sum's
  shape is checked too: without that a global's member was hoisted out
  of a loop that changed it (wrong code in mg m10, mgd m400 at -O 3).
- NOLHINPL (codegen.rs lh_inplace): at -O 3 a hoisted `r = r + k` past
  the rotated guard is made in place, INCW/DECW r or MOVN A,#k / ADDW r,A
  (ag90_wk, ag90_wk2 q1-q3).
- NOGBNKST: the bank load (MOV A,#bnk / MOV ADB,A) placement restarts at
  a rotated loop's guard (ag90_g3 g9, g10, g13).
- NOGUPLHK: a guard whose start value is a hoisted temporary is still
  substituted when only hoisted sets come before it (ag90_g3 g8).
- NOGUPKSET: NOGUPREVK no longer puts a constant in for a variable the
  test itself steps or sets (`while (n-- > 0)`, a constant stepped):
  found as wrong code in a generated program (flowgen 96059, 96139 at
  -O 3) once NOGUPLHK took that guard.
- NOSJBRK3: the step-join of a loop tail (NOSJRET) at -O 3 and up too
  (ag90_n A, I, J, ag90_l v3, ag90_k3 j2-j4).
- NOGUMEMR: a for loop's start value read from a member or element is
  not put into the rotated guard: the variable is tested, its value
  still in A (ag90_o2 p1-p7, sendSDO `for (i = sdo.len; i < 8; i++)`).
Gains on ext: -O 3 623 -> 625, -O 4 and -K SPEED 600 -> 602 (sendSDO in
both copies). -O 0 846, -O 1 682 and -K SIZE 652 unchanged; nothing lost.
Corpus functions unchanged at every variant.
Open: gold hoists many more loop-invariant pure expressions of
parameters at -O 1 and -O 3 (b & 3, b >> 1, ~b, w & 3, `g = b & 3`),
but not plain stores, `g += b`, `b + i` or comparisons; only the forms
above are done. ag90_o2 p6 (`i < s.node`, guard against a member),
ag90_wk2 q4 (constant over 15) and q5 (register order), ag90_ws s4/s5 at
-O 4, ag90_g3 g11/g12, ag90_n K (a while with a break), ag86_e h2/h3
and proceedPDO (frame order and guard) still differ. The constant
init sinks at -O 3 (ag86_k) were left to the "sinks before loops" work,
and ag80_m m640/m641 are register-order (allocator) work.

## Agent 92: -O 1 ext misses grouped, row reads, a stored byte's mask (probes pa92 ag92_*)

- NOROWRD (opt.rs allocate_w0 weights): with NOHROWW's loop-hoisted rows
  (`.lh`), each row made from a variable at a different scale counts as
  one more read of that variable. Rows at the same scale share one
  product. This decides `i` before `j` in NDD22.c InitNDD and `j` before
  `i` in NDD21.c InitNDD21 (ag92_o o1 once, o2 and o3 twice, ag92_n n1,
  n3).
- NORSBNOR (reuse_stored_byte): for a byte just stored and read back for
  a mask, the byte's own mask is used (`ANDW A, #240`) when a compare or
  a return follows. A field's store, whose OR follows at once or later,
  still takes the word mask (`#-241`, `#-16`) (ag92_z z1, z2, ag92_w w4).
  The written constant's sign is lost at that point, so `& -16` (ag92_x
  x1) and `& 0xFFF0` (x2) still differ.
Gains on ext (base cf22bbe): -O 1 683 -> 684 and -O 3 623 -> 624
(InitNDD). -O 0 846, -O 4 600, -K SIZE 653 and -K SPEED 600 are
unchanged, nothing is lost, and the mod lines are clean. The corpus is
unchanged at every variant.
The 96 remaining -O 1 misses by first cause. The counts are approximate,
because some functions show more than one cause, and the MB90F591 and
MB96F330 CanOpen copies count twice:
- 17 kept global address (`.g`) choice or register: parse_cmd x3,
  receive_line_echo, CyclicModules, arp_manage, OWSearch, PIN main,
  ObrCmd, ObrCmd_R, DriverNDD, bootpc_run, CreateAndSend_Pkt_UART0,
  write_spi_reg, DIOv2 main, ReadAdc, DriverCanOpen. Gold's choice
  depends on competing locals: `j` used in a later loop suppresses it
  (ag92_d-h, k, q). Not solved.
- 8 the next function's parameter record only (`._FPARAM` register
  against the frame): receiveMsgHandler, getODentry x2, fwait,
  CAN2_SendMessage, https_findfile, udp_close, Send_Pkt. Each is fixed
  when the following function's stand-in is.
- 17 a parameter stand-in kept against a reload: setODentry x2,
  f_can_receive, CAN_SendMessage, CAN_ReceiveMessage, process_ip_out,
  udp_send, https_eventlistener, scanOD x2, get_host_by_name, tcp_out,
  getReadResultNetworkDict x2, hex_convert x2, erase. Gold prefers a
  multiply's CSE (`bSubindex * 6`) to the dwSize stand-in for RW2, and
  does not use RW6 or RW7 (ag92_s, u).
- 12 the register order of locals: arp_get_response, icmp_in,
  onCANReceive x2, dhcpc_eventlistener, smtpc_eventlistener, https_run,
  Inputhex, erase2, write2, and process_ip_in, process_tcp_in,
  process_udp_in (the `.mo` kept member).
  - The `.mo` temporaries clash with every other local (the
    NE2000ReceiveFrame rule), so in ip.c and tcp.c they miss. The miss
    drops `.cv`/`.ct`, and with them `.csgm`. Gold puts `.mo` in RW7,
    shared over time with a long sum kept in RL3.
  - I tried giving `.mo` a register whose holders are all dead over its
    statement (RW7 first). That lost tcp_init's record, because
    tcp_in's other misses (`.pcs` x8, `.cv` x4) still drop the rest.
  - Gold also keeps ip_in's `dip` test long in the frame (`MOVL
    @RW3+-8`).
  - These need a wider change and are left open.
- 14 the frame's layout or slot order: buildPDO x2, buildPDO_CASH x2,
  proceedPDO x2, read/writeNetworkDict x4, SDOmGR x2, proceedSDO x2.
- 10 a long in a register against the frame: write_MHX_com x2, write,
  pop3c_run, GetPak_Uart x2, CAN_n_IRQ x3, erase.
- 14 the code's shape, CSE or evaluation order: setup_can0/1,
  canRcvHardMB90591, dns_eventlistener, fifo_get_free_size (the inline
  order, agent 88's lead), fifo_pull_uint32_nocheck, HighDensPageWrite,
  initCANopenMain x2, proceedSYNC x2, f_can_send, heartbeatMGR, Terminal,
  pop3c_eventlistener.
- 4 others.
Open:
- parse_cmd (ag92_b, v): for a byte register local stepped or
  compound-assigned inside a compare against memory, gold computes the
  new value into a temporary and copies it back. It then does `CMPW A,
  RWt` with the swapped condition. The temporary is RW1 in a leaf, RW4
  with calls, RW0 for a global.
- fifo inline (ag88_i): gold evaluates `L` before the inline body. For a
  member load only the pointer goes to RW1. The inline parameter goes to
  RW5 and the result to RW4.
- ag92_o o2, o3: the second `.lh` is in the frame here, in RW6 in gold.
- A bitfield set from an int call: gold extends after the copy back
  (ag92_z z1, z5).
- DIOv2 main (`#LI_1` in RW7 in gold) and pop3c_run were not solved.

### Coordinator: NOGUMEMR only for a single comparison reading the variable (NOGUMEMC)

Agent 90's NOGUMEMR (the first test of a rotated loop whose variable starts
from a member or element read kept as written) also fired on a compound test
that does not name the variable, `i = ga[k & 7]; while (!((m1 || p->v > 1)
&& !(gs.b && gs.c == 2)))`, and gave one label twice there: an assembler
error at -O 3, -O 4 and -K SPEED (longgen l186, gate set lg2). It now applies
only when the test is a single comparison that reads the variable, as in all
its gold probes (pa90 ag90_o2 p1-p7, ext sdo.c sendSDO `i < 8`), which are
unchanged. Whole-program test csh76.
## Agent 95: parameter stand-ins against a kept product, a pointer to a long stored through (probes pa95 ag95_*)

- NOCSEPSR (opt.rs allocate_w0 order): at -O 1 and -O 3, in a function
  with calls, a kept product (`.cse = bSubindex * 6`) is ranked ahead of
  every parameter stand-in it meets. Gold keeps the product in RW2 and
  reads dwSize from the frame even with six reads (ag95_f f13-f33,
  ag95_g). With seven or more reads the stand-in outranks the far pointer
  `ptrTable` instead, which goes to the frame, and both words get
  registers (f43-f63, ag95_a a7, a8). That case is not made. The product
  is not moved ahead of a stand-in that it is made from (at -O 3
  getODentry keeps bSubindex in RW2). Not at -O 4 or -K SIZE either,
  where getODentry keeps that stand-in too.
- NOCSEUE (opt.rs flow): a `.cse` set to arithmetic at the head of a
  node's comma chain is not live into that node. It then shares a
  register with a stand-in whose last read comes before it (ag95_a a3-a6,
  c3: dwSize and `bSubindex * 6` both in RW2). A `.cse` holding an address
  (`&buf`) stays live back over its statement, as gold has it (ext ser.c
  main). Where it is so set, it still interferes with everything its own
  node reads. Without that the code got wrong: cg c37 f0 `tb[i + 1] =
  ti[j]` built the address in RW1 over `i + 1`, which was kept in i's
  RW1. This change
  alone gains nothing on ext.
- NOLPTRUSE3 (opt.rs cse_params): the original folds repeated reads
  through a pointer. Even so, a pointer-to-long parameter with three uses
  it cannot fold is kept in a register. Such a use is a store through it,
  or a read after a call or a store. ag95_p: p2-p6 and q2-q6 store through
  it, r3-r6 read it between calls. This puts scanOD's `errorCode` in RW2,
  which fixes setODentry's record of the next function's parameters.
Gains on ext (base 68c154b): -O 1 684 -> 688 (setODentry x2, getODentry
x2) and -O 3 629 -> 631 (setODentry x2). -O 0 846, -O 4 605, -K SIZE 654
and -K SPEED 605 are unchanged. Nothing is lost, and the mod lines are
clean.
Open:
- A copy of a kept product made at the first join. This happens when the
  product is made in the function's first block and is read after two
  later labels. At the first label gold copies it (`MOVW A, RW2; MOVW
  @RW3+-2, A`, or `MOVW RW1, RW0` when a register is free). The block
  there reads the original, and later blocks read the copy (ag95_d d1-d9,
  ag95_h h3-h7, ag95_u u1, u2, ag92_s s2; ext can.c CAN_SendMessage).
  There is no copy when a label comes before the product (d0, e0, h2), or
  when it is read in only two blocks (d5). With five reads it goes
  straight to the frame (e2). Not made; about 9 ext misses show this form.
- A stand-in with seven or more reads against a far pointer local (above).
- A pointer-to-long stand-in and a word stand-in at equal weight: gold
  puts the pointer in RW0 in some cases and not others (ag95_t t00, t11,
  t21, t31 against t10). Not solved.
- The other group 3 functions (f_can_receive, CAN_SendMessage,
  CAN_ReceiveMessage, udp_send, hex_convert, getReadResultNetworkDict,
  erase, ...) also differ in CSE forms, not only in registers.
- pop3c_run (group 6): gold keeps `pop3_client+16` in the frame and keeps
  the widened word in RL0, a CSE of the global member's long. This is
  a difference in form, not in the register choice.
- Wrong code already on the base (68c154b), not from these rules:
  longgen 101665 at COMPACT and LARGE, -O 3 and -O 4. The ninth line is
  wrong (f0(1911, ...): r and gl). Gold's own build prints the right
  value. Not reduced.
## Agent 94: general loop-invariant hoisting of pure integer expressions (2027-01-01, probes pa94 ag94_*)
The rule (gold probes ag94_a-ag94_f, about 150 functions): at -O 1 and
-O 3, not -K SIZE and not -O 4, gold moves any invariant pure integer
subexpression out of a loop into a kept temporary, set after the loop's
start value: &, |, ^, <<, >>, ~, unary minus, *, / and % by a constant
(not 0 or -1), sums with any constant, and nests of these ((w & 3) << 1),
of one or more variables (w & v, w * v), byte, word or long. It does so
in call arguments, stored values, and sums and comparisons with a
variant part, for for, while and do loops. The value goes to the
outermost loop it is invariant in, with no copy in the inner loop; an
inner loop's invariant goes to that loop's start. Not moved: a bare
variable or cast, a value read only on a way out of the loop, a variable
the loop start sets to a constant (folded instead), a narrowing to a
byte, a pointer sum's index part (it stays an address displacement).
Reads of parameters and locals (not address-taken, not volatile); reads
of named globals only when the loop has no call and no store through a
pointer (stores to other named globals and arrays do not block it).
- NOLHXPURE (opt.rs lhx_key, keys at or below LHX_BASE, interned by a
  signature of the expression and its variables' identities): the rule
  above. Refused whenever any variable it reads is set or stepped in the
  loop (LHX_SETV), the loop stores to a global it reads, or it calls.
  NOLHXWH: while and do loops; NOLHXOUT/NOLHXAFT: a value read only in
  an exit arm or after the loop; NOLHXIN: an old candidate shared by two
  of the new values stays the old candidate (InitNDD21 i*8+10, i*8+26);
  NOLHXKST: a variable the loop start sets to a constant; NOLHXGLOB:
  globals; NOLHXMV: more than one variable; NOLHXMUL: a product of
  variables; NOLHXREJ: keys the loop refuses are dropped before looking
  again, so inner products still go (af_heard_add, rds_debounce_value);
  NOLHXNEST: a value read outside the inner loops too gets an inner copy
  (ag94_f f1). A byte value is kept in a word read through a cast, so no
  ZEXT (ag94_a a6, ag94_b b26).
- NOLHXWMEM: a local struct's byte or word member widened to a long is
  kept widened (ag90_g3 g11).
- NOLHXGRD (codegen.rs): at -O 3 a guard reading one of these values sets
  it before the guard and tests the temporary (ag94_d d1 `i < (n >> 1)`).
- NOLHGMEM: a guard reading a kept local struct's member tests the
  member and the value is set after the guard (ag90_o2 p6).
- NOLHWINPL: NOLHINPL's in-place `r = r + k` with a constant over 15,
  MOVW A,#k / ADDW r,A (ag90_wk2 q4).
- NOP54CTR (opt.rs RW4/RW5 finalize): a leaf loop of two locals, the
  counter stepped in RW4 spanning the kept value in RW5: the counter to
  RW5, the value to the lowest free of RW1, RW0, RW2, RW6, RW7 (ag94_a
  a3, a9, ag94_d d5, ag94_e e1, e5, e8, e9, e13). Not when either is read
  through @RW4/@RW5. NOP54IDX: RW5 read as @RW5+_sym keeps RW4's the
  plain order (ag94_f f15).
Ext: no function gained and none lost at any level (-O 0 846/846, -O 1
683/780, -O 3 628/780, -O 4 605/764, -K SIZE 654/780, -K SPEED 605/764);
mod unchanged. initCANopenMain, buildPDO, proceedSDO, write2 and
bootloader _write now hoist as gold does but still differ in frame order
or RL2/RL3 allocation. Corpus functions unchanged at every variant.
Open: gold hoists a comparison as a value (ag94_b b30 `use(w > 3)`);
coalesces `x = w & 3; use(x)` into the kept register (ag94_d d12); at
-O 3 hoists whole invariant stores to globals (ag94_a a2, a8, a12
`g = w & 3` after the guard). ag90_wk2 q5 (k before the kept value in
register order), ag90_g3 g12 (`&s.d[s.node]`: gold takes s.d's address at once, ours &s plus 2), ag90_n K (`while
(get(1)) break;`: gold drops the test and lines it at the break's line)
still differ. Many -O 3 probe functions still differ in unrolling and
line records, not in what is hoisted.

## Agent 96: -O 3 endless loops inside loops, inline copy pairs and spans (2027-01-01, probes pa96 ag96_*)
- NOINFINLP (codegen.rs For, -O 3 late): an endless `for (;;)` inside
  another loop keeps the empty statements' lines and gives its own line
  twice ahead of its top, as after code; an if's then label is not taken
  as its top (ag96_a a6, ag96_b b1-b5, b9, ag96_c c1, c2, c4-c8, ag96_d
  d3, d4, u73 il.c r5; ext http_server.c https_init).
- NOINFOWNL: when the label just before is the loop's own top (only its
  own jump back refers to it), NOFORINFL's lines stay as they are, being
  its body's (ag96_a a2, ag96_b b6, b8, ag96_c c3, ag96_d d6, u73 dl.c q2).
- NOINFCASE: NOINFEMPTY also past an unconditional jump, a case label
  (ag96_d d1).
- NOPREINF: a for loop's pre step label is not taken when the body's
  first if has an arm ending in a loop that never ends (ag96_a a6, ag96_b
  b1, b2, b10, ag96_c c1, c2, c4-c6, ag96_d d4).
- NOINLPAIR (inlbody.rs take): a later operand whose only effects are
  calls made in line too, with arguments that have none, no longer stops
  the earlier one being inlined: both go in, in order (ag96_e e1; ext
  PakUart.c `CRC(..) == Calc(..)`).
- NOCPYSPAN (codegen.rs inl_end): a copy whose last return was taken out
  as its value takes one more label in its span (ag96_j j1-j9, ag96_h h2,
  h3, h6, m11in c3-c5). Not when loops are made late (-O 3/-O 4/-K SPEED):
  there the late numbering differs on the base already, and the +1 drifts
  further (ag96_l l1-l3, ag96_k k1-k5).
Ext: -O 3, -O 4 and -K SPEED gain https_init (630/780, 606/764, 606/764);
the others are unchanged (-O 0 846/846, -O 1 684/780, -K SIZE 654/780),
none lost; mod unchanged. Corpus unchanged at every variant. Whole
programs right except arrgen 102089 -O 1 (SMALL, MEDIUM), the base's
NOLHXPURE ordering bug (right with NOLHXPURE=1, wrong on the base too).
Open: at -O 3 an inline copy's span differs from gold's (ag96_k, ag96_l:
ours one label short with a returned value, so later functions drift).
m11in c7's constant-argument copy of f3 has span 8 in gold and 9 in ours
(gold seems to count only the labels used). ag96_f and c7 differ only in
register allocation. uil r5 -O 3: gold keeps `NEGW A` after `MOVW RW0,A`.
ag90_n K, ag90_g3 g12, ag94_a a2/a8/a12 store hoists, ag94_b b30 and
ag94_d d12/d17/d18 are still open (d17: gold `ADD A,#1` byte add for
`(unsigned char)(b + 1)`; d18: gold reads w inside the loop and does not
keep it).
### Agent 94: NOLHXPURE's wrong code at -O 1 (NOLHXCSEF, NOBCLATE1, NOBCLATEX)
Three gate programs (csh77-csh79, agent sets a7508, a7549, a7619) and
arrgen 102089 (csh82) gave wrong results at -O 1 with NOLHXPURE. None was
a wrong hoist. The new kept values gave shapes that two older passes
got wrong:
- NOLHXCSEF (opt.rs insert_first_cond): cse_scaled's common `k * 2` in a
  loop's start was set at its first read in walk order. In a kept
  `.lh = (k*2)%3*8 + (k*2)%4*2` (a long sum) the right side is made first,
  so the value was read before it was set (a7619 f0, LARGE). When the
  start's part reads the value more than once, it is now set before
  that part.
- NOBCLATE1 (codegen.rs, a byte store whose value calls): the "address
  after the last call" form is used only when the value makes one call.
  With two, the last in walk order was not the last made, and a helper's
  scratch register took the address (a7508 f0, SMALL and MEDIUM).
- NOBCLATEX: once that address is made, the register stack top moves
  past its register, so the rest of the value does not copy a kept row
  into it (a7549 f4, `MOVW RW5, RW2` over the address in RW5).
Ext and mod are unchanged at every level, with nothing lost; the corpus
is unchanged.

## Agent 93: -O 0 helper order, ?: and &&/|| values as operands, far element stores and left operands, bank names (2027-01-01, probes pa93 ag93_*)

Matching gold at -O 0 (new code in src/hxord.rs unless said):
- word helper calls (signed `%`, `/`) in an expression are all made first,
  in order, each kept in a register (RW0, RW1 while free, then the last in
  RW4, the others from RW7 down; longs RL0, else the last in RL2, the
  others in RL3), then the rest reads them (NOHXORD; ag93_b, ag93_d,
  ag93_e). One helper alone that the plain order makes first anyway (the
  same lines up to its call): the plain way, nothing kept (NOHXPLAIN1;
  `rp[2 - 1 - k % 2]`: CALLP MODW; MOVN A, #1; SUBW A; NEGW A). A near `*addr = val` statement makes the address's helpers,
  then the value's, the address, then the rest (NOHXSTORE; ag93_v); a
  computed dividend there with RW0 held goes in RL3 (NOHXDIVL3).
- a ?: operand (the other a variable or constant) is made into its
  temporary first and then used as a local variable would be (NOCTOPND;
  ag93_t, ag93_u). A && / || value likewise, a computed left operand
  spilled to a frame slot planned after the value's (NOLANDOPND,
  NOLANDSPL; ag93_s, agent 91's lead).
- `*p = v`, `p->m = v`, `g[i] = v`, `p[i] = v` with a ?: inside v (not v
  itself): the pointer and the scaled index go to frame slots planned
  after the statement's ?: temporaries, the address is made again after
  the last ?: (NOCSPADDR in codegen.rs; ag93_c c1-c3, c5, c6, c10-c12,
  ag93_a; agent 91's lead 1). Two ?:s with a spilled left (c4, a3) are
  left open.
- far data, a long element store whose value is more than one long
  helper: the helper first into RL3, the address into RL0, the rest, the
  store through RL2 and ADB from RW1 (NOFXHROW, NOFXHROW2; ag93_g). With
  RW0 held and the dividend read through a far pointer variable: the
  pointer in RW7 first, its bank set, then the divisor (NOHXDIVP7). A bare
  helper value keeps the index made first even when it calls a helper
  (NOFDIXHLP in faraddr.rs; ag93_f).
- far data, a long global `op` a value read through a far pointer
  (`g + *p`, `g ^ (*p | 3)`, `b + sp->y`): the global first in RL0
  (NOFLLEFTP, NOFLLEFTM; ag93_j, ag93_h h1, ag93_n n16); `g op a[i]`
  with a computed index: the index in RL0, the global in RL3, the address
  in RW0 and ADB (NOFLLEFTE; ag93_j j7-j9). These were refused before and
  made the last-resort way.
- a long global less a computed value: the value first, in RL0 (as for a
  frame long; not in far data when the value reads through an address)
  (NOGLSUBR in codegen.rs; ag93_j j5, j6).
- a narrower value widened on the left, a long product by a constant or
  another widened value on the right: the right first (NOWLRMUL,
  NOWLRCAST in codegen.rs; ag93_q2, ag93_q q10); not an index scaled for
  an address (the column first there; mod audio).
- far data bank names: a global on the left of a computed right names the
  bank (NOBNKFIRST; ag93_k), a member of one too (NOBNKMEMB); a variable
  shift's shifted global (NOBNKSHV; ag93_n n2, n13); a long helper's left
  when its right is read first (NOBNKHLP; n11); `g op= v` names g
  (NOBNKCOMP; n3, n4). A hint already given is not replaced. Gold seems to
  name the bank by the first global in source order among those read
  before the next bank change; these rules cover the cases seen.

Wrong code fixed (found by the whole-program checks and by the coordinator):
- -O 1 and up, far data, finalisation: a word of a pair read after a
  branch join was taken as the word's own, not the pair's, and moved with
  the word (`lp` in RL0, `*lp = c ? x : y` stored through RW0 after the
  ?:'s join; the store went to ADB:@RW7, an earlier pointer's low word,
  so the wrong element was written). The word's owner is now followed
  over branches (a label takes the join of its fall-through and every
  branch to it); a read where the paths disagree is refused and the
  function made again (NOHALFJOIN in opt.rs finalize_regs; longgen
  101665, pq305 q.c, added to the csh set as csh80 and csh81).
- far data, a store through ADB made the general way (the address and
  its bank first): a far symbol read in the value (its bank load placed
  later) now counts as setting ADB, so the value is made first and the
  address after it (NOADBSYM; with NOFARLCOMP the store of
  `*lp = c ? (gl >> (gc & 15)) : 5L` went to _gc's bank). Probes pa93
  ag93_fb, ag93_fbm, ag93_fc (?:, &&, ||; longs, words, bytes; pointer
  arguments, globals, elements, members, compound stores), all models
  and levels, right; none of the whole-program sets has an ADB:@RWn
  access after a bank symbol's load in far data (pa93 adbscan.py).
- -O 0 (my own rules): the helper-first order (NOHXORD, NOHXSTORE) no
  longer runs with a table address pending after a helper call
  (byte_call_store), and a failed try puts that back (csh27-29
  `buf[j] = (unsigned char)('a' + j % 5)` lost the address); the
  address made again after a ?: (NOCSPADDR) is refused when the value
  keeps a register it uses over the ?: (mg m12 `p->u = (short)(head->v &
  (c ? x : y))` read p for head->v).

Measured on 40 longgen (L, 192 functions a model and level) and 40 mixed
generated programs (G; 371 at -O 0, 351 at -O 1), exact functions, base ->
now: L SMALL/MEDIUM -O 0 32 -> 42, -O 1 18 -> 19; L COMPACT/LARGE -O 0 23
-> 35, -O 1 16 -> 22; G SMALL/MEDIUM -O 0 146 -> 168, -O 1 59 -> 59; G
COMPACT/LARGE -O 0 114 -> 115, -O 1 43 -> 43. Last-resort fallbacks
(SIMPLEFN): L COMPACT/LARGE -O 0 25 -> 16, -O 1 24 -> 15; L SMALL/MEDIUM
-O 0 13 -> 11, -O 1 7 -> 6; G unchanged (22/19/13/47/44/39).
Open (far data, -O 0): element stores whose value reads other elements at
computed indices (gold makes every index first, RL0, RL2, RL3, then each
address; ag93_r, ag93_r2 x5, x7), chained element stores (x2, x3: the
symbol added after the value), `la[i] += b` (ag93_n n9), bank loads after
a && value's zeroing (ag93_s s4), struct arrays of odd element size with
long helper indices (ag93_p p4).

## Agent 97: a kept product copied past two labels, far table pointers against stand-ins (2027-01-01, probes pa97 ag97_*)

- NOJCPY (opt.rs cse_joincopy): a kept product `(int)b * K` or
  `(x op y) * K` (K not a power of two, at least 3, used only as an
  address index) made in the function's first block after a call is
  copied at the head of the first later statement that reads it, when
  the first if's arms do not read it and the next if's else does not.
  Later blocks read the copy; either may be left in the frame (JCPY_FR),
  so a missing register no longer forces the plain fallback (ag97_d d1-d9,
  ag97_k, ag97_m, ag97_p, ag97_r, ag97_u u9; pa95/pa92 copies). At every
  CSE level.
- NOSTDFAR: a named far pointer set once (from a call) and read at least
  twice, in a function with a call and no loop, goes after a word stand-in
  it interferes with whose weight is at least its own plus four, so the
  pointer goes to the frame (ag95_f, ag95_g g2x/g3x, ag95_a a7/a8/b7/b8).
  Not one set in each arm of a switch (mod audio_set_tone), not one read
  once (ag92_t t2), not in a function with loops (ext bootloader.c write).
- NOMIXFR (codegen.rs): a member of such a frame pointer indexed by a
  simple variable, in a function that is not a leaf: `MOVL A,frame`,
  `MOVL RL2,A`, the index's sum, then `@RL2` and `ADDW A`, as gold.
- NOKSPSR: NOCSEPSR (and NOSTDFAR) at -K SIZE and -O 4 too (ag95_g g23-g25;
  ext objacces.c setODentry).
- NOKRUNLV: NOCSERUN/NOKPRUN's RW4/RW5 order for a product in one run at
  every level (ag97_o o2; ext objacces.c getODentry at -O 3, -O 4, -K SIZE);
  above -O 1 not for one live through a call (it left a generated
  program's product without a register, so the function fell back).
- NOANDRLV: NOSCANDR (a product first made by an and's later operand is not
  kept across blocks) at every level (ag97_o o1).
Ext: -O 3 634/780, -O 4 610/764, -K SIZE 658/780, -K SPEED 610/764 (getODentry
and setODentry gained); -O 0 846/846 and -O 1 688/780 unchanged; none lost,
mod unchanged.
Open: agent 92's group 2 (next function's parameter record) does not follow
from these; CAN_ReceiveMessage is a leaf register-order difference (gold puts
the product in RW0 and the stand-in in RW1; ag97_w). ag97_o o3 (a product
first read in an and's later operand, then after it) and the block-local
`t+2`/`@RL0` load CSEs in ag97_k k8 and ag97_m m1 remain.
### Agent 98: call-argument splits, switch exclusions, kept values and frame struct indexes
Ext gains: setup_can0 and setup_can1 at -O 1 and -K SIZE (nothing lost at
any level; mod and the corpus unchanged). Rules, each with its own flag:
- NOACSPLIT1, NOACSBYTE, NOACSSUB, NOACSKR: the call-argument split
  (arg_call_split) from -O 1 up as well, with a byte call widened to a
  word, a trivial `SUBW` and a constant right operand. NOARGVBLOC: the
  byte argument form for byte register locals too.
- NOSWXTAB, NOSWXBYTE (switch_excluded): a switch made as a table keeps
  every case; for a byte switch only the excluded case 0 is dropped.
- NOBSTEPZX: an unsigned byte step's widened word is not widened again.
  NOIPOWN1: `x + 1` where x's register is not read again is made `INCW`.
- NOLHNSUM, NOCSBGSUM, NOCSBSIBCP, NOCSBSIBONE: a hoisted inner copy plus
  a row product made as one kept sum, and a block row CSE shared with a
  sibling loop's hoisted value (initCANopenMain shape; its outer value's
  register is still open, allocator).
- NOLHNARST: a word parameter narrowed to a byte is not hoisted when it
  is a plain store's value (gold reads it in the loop, ag94_d d18).
- NOLHXCMP: a comparison's or `!`'s value, of locals and parameters only,
  as a call's argument or a store's value, is hoisted at -O 1 and -O 3
  (ag94_b b30; not a test, not a global).
- NOLHNAMED: a named local set once in a loop to a hoisted value, its
  store dropped: its symbol names the kept value's register (ag94_d d12).
- NOFRIXASSOC (pmem2.rs): outside a loop, an array member of a frame
  struct indexed, `(&s + x) + c`, is made `&s + (x + c)`. NOFRIXBYTE: in a
  loop with an unsigned byte index in memory, `MOVEA RWr, @RW3+(o+c)`
  first (ag90_g3 g12).
Left open: `while (c) break;` (ag90_n K): gold keeps only c's side
effects, and lists the while's line at an outer loop's bottom; no ext
function has it. Also left open: the -O 3 invariant store hoists (ag94_a
a2, a8, a12; ag98_r c12), dns_eventlistener's byte call forwarding, and
canRcvHardMB90591's bitfield address CSE.
## Agent 99: the bank checker across blocks, -O 0 far bank loads and element stores (2027-01-02, probes pa99 ag99_*)

- bankchk.rs `check` follows ADB over labels and branches: each block
  starts from the join of its fall-through and every branch to it (a
  worklist over the blocks; values that differ on two paths become a phi,
  equal only to itself), and a far access through `ADB:@RWn` reads the
  ADB its path set, so a bank left from another pointer on one path is a
  mismatch (NOADBJOIN). The register checker (`alloc`) does the same for
  ADB (NOALLOCADB), and a word helper's dividend (AH before CALLP
  MODW/DIVW/MODUW/DIVUW/MULW) now counts as its input, a word kept in
  RW4/RW5 over the call followed through hold_over's move (NOHLPAH).
  Proof on 2169c70 (the NOHALFJOIN wrong code): csh80/csh81 in four
  models at five levels were 12 wrong, with the checker all 40 right;
  q.c's f0 is refused (block 4: ADB:@RW0 against ADB:@RW7) and made
  plainly. With NOFARLCOMP=1 the old ADB overwrite (pa93 ag93_fb, fbm,
  fc) left 92 accesses after another bank's load; with the checker none.
  On the base nothing new is refused: BANKCHK 4554, ALLOCCHK 1755, the
  same functions (ext, mod, 200 mixed and 100 longgen programs, four
  models, -O 0/1/3/4, -K SIZE).
- far data, a bank load after `MOVN A, #0; MOVW <frame>, A` that a
  conditional branch follows (a && or || value zeroed first): after the
  zeroing store (NOZEROBNK; pa99 ag99_s t1-t5, t11, pa93 ag93_s s4, s7).
- far data, a bank load in a block starting at a used label, only index
  work (EXTW, reads of the frame or registers into A, MOVL RLn, A)
  before the load, A set afresh: at the label (NOLABBNK; ag99_s t1, t2,
  t12, ag99_u u1, u3, u5, u8).
- -O 0 far data, `a[i] = f(b[j][k])` with a helper or worked-out index:
  every index first (the destination's into RL0, a scaled row into RL3,
  the column into RL2), then both addresses, the element read through
  RL2, the value, the store through RL0 (NOFARIXST; ag99_v v3, v4, v8,
  ag99_w w1, w2, w5, w7, w12, ag99_m1 a3).
- Debug aids: DBGHOLDWHY=1 prints the first ??? line of each failed try
  (WHYHOLD/WHYPLAIN/WHYSIMPLE); DBGFINDUMP=fn dumps the register
  checker's input.

Far fallbacks in the mixed set (COMPACT/LARGE), by cause: a register set
over a live local 337 (allocator), RW4/RW5 live over CALLP MODW 252,
MOVL RLn, A over a pending RW4/RW5 152, over CALLP MULL 114, MOV R0, #N
104, over MULUL 87. Fallbacks over the fixed set: HOLDFN 5958 -> 5956,
SIMPLEFN 3690 -> 3686. Open: ag99_s t8 (byte operand), t9, ag99_u u4
(comparison value), int 2-D and 4-index element stores (w8, v6: frame
temporaries), pa93 n9, p4, c4, r's chained stores.

## Agent 100: frame slots of never-tried locals, kept rows in loops over a call (2027-01-02, probes pa100 ag100_*)

- NOADRFIRST (codegen.rs func_inner, after NOSPILLORD): named locals never
  tried for a register (address taken, aggregates) take the nearest slots of
  their size, in their own (reverse declaration) order, ahead of the spilled
  register candidates and the temporaries. Gold's pdo.c buildPDO: the
  addressed pointers at -2, -4, -6, then the spilled pSize at -8, `.lh` at
  -10; the addressed byte `size` at -11 before the spilled `subInd` at -12;
  proceedPDO and writeNetworkDict likewise. An addressed struct and one
  passed by value keep their order (mod h18_reset).
- NOPADDRUB: `&sym.m[b]` with b an unsigned byte register local: `MOVEA A,
  @RWn+_sym` and the member offset added, as for a word index (ag100_a a2,
  ext buildPDO `&process_var.data[offset]`).
- NOCSBINLP (opt.rs allocate_w0): near data, a kept row (`.csb`) over a call
  whose every reference is in a loop tries RW0, RW1, RW2 before RW7/RW6
  (NOCSB67), so it is addressed `@RW0+_tab` (ag100_d d1-d4, ag100_e e3, e5,
  e6). Never RW4/RW5, and not in far data, where the code about a helper
  call sets RW2 and RW4 (a generated program fell back). NOLPCSBFIRST: such
  a row goes before a named byte local, the row RW0 and the byte RW1; a word
  local keeps RW0 (d3, d4).
- NOVOLIXA (codegen.rs binop): in a test, a word member of an I/O or volatile
  variable against an element at a kept index already in RW0-RW3: `MOVW A,
  I:mem` then `ANDW A, @RW0+_tab` (ag100_f f1, f3 = pa39 ag39_a). Not in a
  value (`g += RCR & tab[i]` keeps the register form, ag100_m m4).
Ext (base ac0f1c2): -O 1 688 -> 690, -O 3 634 -> 636, -O 4 610 -> 612,
-K SIZE 658 -> 660, -K SPEED 610 -> 612, -O 0 846 unchanged; buildPDO x2
(-O 1, -K SIZE), onCANReceive_0/1 (-O 3, -O 4, -K SPEED). Nothing lost, mod
unchanged, corpus unchanged at every variant.
Open:
- onCANReceive_0/1 at -O 1 and -K SIZE are label-only now. A stepped loop
  led by `if (c) break;` (or return) with a later `if (c) continue;`: gold's
  continue target is the continuing if's own number (+6 from the loop's
  top), ours the step label taken before the body (+1) (ag100_g g1-g5,
  ag100_h h2-h5). Even with no continue, the next if-else's labels are one
  lower in gold (ag100_k k1): the leading break-if seems to number one label
  fewer there. Pushing no step label (numbers kept) gives +7; taking its
  number back gives the right continue but the exit one low.
- d1/d2: a plain volatile variable (not a member) on the left of `&` with a
  kept row: gold reads it into RW4 before the row is set (the row's setting
  is made mid-expression there, at the statement's start in ours).
- ag100_a a1: a parameter's stand-in passed on in a loop against a byte local
  stepped there: gold gives the stand-in RW0, the local RW1.
- ag100_c c1: a local whose only other store is dead before a return and whose
  one read is an empty `if (!found);` is dropped whole by gold (constant,
  then the empty if gone), ours keeps it in a register; this is ext sdo.c
  writeNetworkDict's `SDOFound` (its file also has label drift from earlier
  functions).
- ag97_w w3-w5 (CAN_ReceiveMessage): of two `.cse` products in a leaf, gold seems to
  give RW0 to the one live longer and the other RW1; ours puts one in RW4
  and cannot use `INCW @RW4+LI_2`.
- The other frame-layout functions (SDOmGR, proceedSDO, buildPDO_CASH,
  readNetworkDict) differ first in which locals get registers, not in slot
  order.

### Coordinator: NOLABBNK only at a value's join (NOLABBNKJ)

Agent 99's NOLABBNK (a far bank load moved up to a label the statement's
part starts at) also fired at a label ending an if, the next statement's own
operands read after it: the runtime library's _heap lost its -O 0 match in
COMPACT and LARGE (`brk = _htop + size + _HHDR` after `if (..) return 0;`:
gold loads _htop's bank after the index work). It now applies only when the
first read after the label is the value set aside just before it (the join
of a && or || value's ways), as in all its gold probes (pa99 ag99_s, ag99_u,
unchanged).
### Agent 101: -O 3 late loops: string numbering, line records, copy spans
The 58 ext functions exact at -O 1 but not at -O 3 (base 2cfec71), by
first difference:
- Registers, parameter stand-ins, the next function's ._FPARAM or frame
  (allocator): GetCan0Data, GetCan1Data, onCANTransmit_0, onCANTransmit_1,
  setNodeId x2, masterReadNodeState x2, resetSDOline x2, SetupCAN,
  Flash_sector_erase, WriteFlashBuff, HighDensByteRead x2,
  HighDensSequentialRead x2, LowDensSequentialRead, HighDensByteWrite,
  Getch2, ctobits, HexToBinD, CanSendMsg, conv_dec, Div10, OstatokDiv10,
  SendCanBuf, SendCanBuf_R, StrHexToLong, StrHexToLong_R, CanSendMsg_R,
  wait_mks_R, ResetCan, receiveMsgHandler, fifo_pull_uint32_nocheck,
  FSMv2 main, dhcpc_read_n_bytes, dhcpc_send_message, ip_checksum_buf,
  tcp_check_cs, tcp_initseq, tcp_mapsocket, bufsearch (stand-in place).
- Labels: string (LS) numbering in late loops, DrawCanStatus and
  PrintTimerService (both fixed); late label drift from an inline copy's
  span or earlier functions, AddDataToSend0 (fixed), CRC (now a parameter
  register record only), upcase, pop3c_parsestat, tcp_poll, PUL main
  (mixed `||`/`&&` loop test).
- Line records: setup_can0 and setup_can1, tcp_init (all fixed).
- Hoisting, sinking, known values: CopyLoaderToRam, sendPDOevent x2 (gold
  sinks constant local sets past other statements to the loop entry);
  CAN_GetRxBuffer (a known `number = 1` folded into the guard's test).
Rules, each with its own flag:
- NOLTSTLS, NOLTSTSTR: in the first pass of a function whose loops are
  made late, a late loop's test takes its byte post-step and assignment
  temporaries' LS numbers after the body, and its strings before the body
  (ag101_a-g; DrawCanStatus, PrintTimerService).
- NOXJLPT: cross-jumped code is placed before a late loop's bottom line
  record, as before a do's test (PrintTimerService).
- NOUNREMPTY: an unrolled copy's trailing empty-statement line records are
  given after the jump back, with the closing line (ag101_k; tcp_init).
- NOBBEXLN: a function whose last statement is an if or loop ending at a
  label reached only by a bit branch gives that statement's line there
  (ag101_n; setup_can0, setup_can1).
- NODOAFTRET: a do-while after a return or goto makes the function's loops
  late (ag101_v).
- NOSPANNOLP: loops made late, an inline copy with no loop that ends in a
  taken-out return still counts the return's label in its span (ag96_k1,
  k2, k4; AddDataToSend0).
- NOEMITRETV: NOINLEMITLB not for an emitted inline function whose body
  ends in a value return (ag101_x cr).
Ext: -O 3 640/780, -O 4 616/764, -K SPEED 616/764 (from 634, 610, 610:
setup_can0, setup_can1, DrawCanStatus, PrintTimerService, tcp_init,
AddDataToSend0); -O 0, -O 1, -K SIZE unchanged; none lost; mod unchanged.
Open: `?:` in a late loop's test takes a second LS at the bottom (ag101_h
h1, ag101_i, j4); a for step's string is numbered before the body in the
`?:` string pre-pass (ag101_i i2); -O 3 drops all but the last unrolled
copy's store to a global (ag101_m m4); gold drops a dead loop after a known
global store (ag101_o o3); a final `if (g) return;` is dropped by gold at
every level (ag101_s s9); NODOAFTRET's v1 (switch default return) and w1
(a goto label's first-pass number) are still off; the invariant store hoist
(ag101_z z1, z4, z5, z7: gold stores once in the guard, before the unroll
test; not in z2/z6, value read in-loop) has no ext function depending on
it. tcp_poll: an if/else arm pair around one call, drift of one (ag101_y
is not it).
## Agent 102: far element stores from another element, the helper units first (2027-01-02, probes pa102 ag102_*)

- -O 1 to -O 3, far data (hxord.rs far_unit_store, called from assign):
  `D = V`, D an element of a far array, V reading one other far element,
  every index term of both calling a helper (MODW, MULL). Gold makes the
  helper units first, in the order written, then each element's address,
  the element read, the rest, the store (NOFXUNIT; gold probes ag102_g h2-h5,
  h7, h8, h10-h12, h14, ag102_b b6, ag102_e e3). A unit: each term whole
  when the element has two helper terms, else a MULL product whole, else
  the word helper alone (`MOVW A, RW4; EXTW; MOV R0, #3; LSLL A, R0`
  later). Registers: words RW0, RW1 while free, the last RW4; longs RL0
  while free, the last RL2, the others RL3. Addresses: two held terms
  `MOVL A, T1; ADDL A, T2; ADDL A, #sym+d`; one held long `MOVL A, #sym;
  ADDL A, T` (d 0) or `MOVL A, T; ADDL A, #sym+d`; each into the first of
  RL0, RL2, RL3 not holding a unit still to be read and not set by the
  element's address made after it (h14: the destination in RL3). Not
  when a register variable holds one of the registers, nor when the
  destination's address would overwrite the last unit (h9: gold puts a
  word in the frame there).
- A term the same as one before uses its register (NOFXUSAME; ag102_b b2
  `g1[gi % 3][gj % 5] = g3[k % 3][gj % 5]`, ag102_h i2).
- Four units, two rows and two columns: the rows in the frame (the
  function's two NOHELPSUM slots, the destination's row deeper), the
  columns in RL3 and RL2 (NOFXU4; ag102_h i1, i3, i4, i7, i8, ag102_g h1,
  h6, h13).
- Local arrays, four units: three slots (the rows, then the destination's
  address), the bases from MOV A, USB; MOVEA, the destination's address
  read back into RW0/RW1 before the store (NOFXULOC; ag102_j k1, k2).
- Debug aids: DBGOVERLINE=1 prints the source line of the call a value in
  RW4/RW5 is live over; DBGFXU=1 prints each statement far_unit_store sees.

Fallbacks over the fixed set (400 mixed + 100 longgen, four models, -O 0,
-O 1, -O 3, -K SIZE, -O 4), first cause of each: RW4/RW5 live over CALLP
MODW SMALL 86 -> 86, MEDIUM 132 -> 132, COMPACT 752 -> 744, LARGE 816 ->
808; the others unchanged (MULL 197/197/287/291, MOVL RLn, A over a
pending RW4/RW5 74/74/115/115, MOV R0, #N 33/33/229/229, MULUL 0/0/54/54).
HOLD 7770 -> 7754, OVERCALLCHK 12281 -> 12231, BANKCHK 4384 and ALLOCCHK
2800 unchanged; no function newly falls back. Ext and mod unchanged at
every level (no gains, no losses). The functions that no longer fall back
still differ from gold elsewhere: most generated fallbacks have several
such statements, and the commonest left are gold's own CSE of a helper
inside one element (`g0[i % 2][1 - i % 2]`, RW1), loops whose counters
hold RW0/RW1 (gold's frame temporaries, e1, e2, i5, j2), h9 (a word unit
in the frame), single-helper local elements (k3: gold pushes RW2 unused),
-K SIZE and -O 4 (the value's units first, then the destination whole;
no fallback there in the probes).

### Agent 104: -O 1-only allocator gates widened to -O 3 and up (2027-01-02, probes pa104 ag104_*)
Of agent 101's register/stand-in/._FPARAM group (ext functions exact at
-O 1, not at -O 3), the largest shared cause is the function's second,
late pass at -O 3 and up: its first pass runs at level 1 and so takes the
-O 1-only ranking rules, the late pass (whose allocation is the one kept)
does not. Every `OPT_LEVEL == 1` / `level() == 1` gate in opt.rs and
codegen.rs was widened on its own (78 of them) over the ext files
concerned, then again each on top of the winners; those gaining with no
loss were kept, each under its own flag:
- NOWALKO3 (NOPSWALK): a written pointer parameter's stand-in stepped in a
  leaf's loop first (CAN.c GetCan0Data, GetCan1Data, SetupCAN's record).
- NOCSEFO3 (NOCSEFIRST): two kept addresses over calls, the one set first
  first (appLED.c main).
- NOPLBYO3 (NOPPLBYTE): a read-only pointer stand-in after a named byte
  used in a leaf's loop (StrHexToLong, StrHexToLong_R, tcp_initseq,
  tcp_mapsocket and the next functions' records; ag104_a).
- NOCPXO3 (NOCNTPX): CanSendMsg, CanSendMsg_R at -O 4 and -K SPEED.
- NOLRL3O3 (NOLLEAFRL3): a leaf's long in RL3 when a word takes RL0
  (fifo.c fifo_pull_uint32_nocheck); NOLRL3UX: not when an unrolled
  loop's long product is a `.ux` set from the first copy: its MULL is a
  call the flow does not see (mod kernel key_read at -O 4, -K SPEED);
  NOLRL3ONE: only with one named long in the function (with two, flowgen
  and longgen functions at -O 3 up and -K SIZE set a temporary over a
  live local and were made again: fallbacks rose by 70); NOLRL3FAR: not
  with far data (a long spill took RW4 within its run, narrowgen n111037
  f1 at -O 3, COMPACT and LARGE).
- NOCNIOO3 (NOCNIO4): CAN.c onCANTransmit_0, onCANTransmit_1.
- NOLFNLO3 (NOLEAFNLPS's level test): util.c ctobits, HexToBinD's record.
- NOLTSTEPK (NOLIGHTSTEP): -K SIZE only (SendCanBuf, SendCanBuf_R and
  the next functions' records); at -O 4 and -K SPEED it loses
  CanSendMsg's records.
- NOUCLEAF: an unrolled loop's trip count made by a helper division
  (`.uc = x / 10`) is no call for NOCALLEDLATE's leaf test (ag104_b d1;
  bootloader.c Div10 and OstatokDiv10's record at -O 3).
Widened gates that lost and were left: NOZXHOISTW (build_cmd_b_R,
ServiceBootloadUpd at -O 4 and -K), NOFPBOTH (RamRead), NOLRANKCALL
(ip_checksum, as NOLRCHI found); NOSTEPLH/NOSLHPOST and NOCSELH45 gain
nothing alone.
Ext (base 52d5cf0): -O 3 642 -> 659, -O 4 618 -> 634, -K SIZE 662 -> 675,
-K SPEED 618 -> 634; -O 0 846 and -O 1 692 unchanged; none lost; mod
unchanged; runtime library per-file lines unchanged at O0, O1, O4, KSIZE.
Open: LowDens/HighDens i2c reads (data and numbytes stand-ins swapped at
-O 3: the pointer only stored through is not weighted up; gold ranks it
first), WriteFlashBuff (gold gives the long parameter's stand-in RL0
before the far pointer's), resetSDOline (NOCSELH45 with NOBCNTLH's
widening gets the registers, but the row's stores are then made through
RW5, not `@RW0+sym`), SendCanBuf at -O 3 up (a byte parameter's
promotion hoisted, and an extra line pair at the nested while), Getch2,
CRC's record, receiveMsgHandler, masterReadNodeState, setNodeId,
dhcpc_read_n_bytes, dhcpc_send_message, ip_checksum_buf, bufsearch,
tcp_check_cs; CopyLoaderToRam, sendPDOevent (sinking) and
CAN_GetRxBuffer as in agent 101's entry.
## Agent 105: a kept global's address put first for a loop yields to a heavier local (probes pa105 ag105_*)

- NOGXHEAVY (opt.rs allocate_w0, the loop-first rule): a kept global's
  address (`.g`) that is in its loops only an array's base, never read
  through there, no longer goes ahead of a named local that indexes it in
  none of those loops and weighs more than the global's whole count (its
  stores and reads at constants, with its reads at computed indexes all
  counted, `GFULL`, set by cse_globals). Against such a local the weights
  decide, and the loop counter that does index it is still passed.
  Because the ranking is an insertion sort, the local then also keeps the
  address behind the counter: in write_spi_reg gold gives `i` RW0, the
  address RW1 and the dead `d` RW1 (ag105_c c1; ag105_g shows `d` is what
  matters). Probes: with three stores and two indexed loops (count 5) a
  local of weight 5 leaves the address first, 6 or more puts the counter
  first (ag105_m m1-m6); with six stores (count 8) 8 leaves it first and
  13 does not (n1-n4); a heavier local in the address's own loop, or live
  with it outside the loops, leaves it no register at all, as gold does
  (ag105_p p1-p6, ag105_k k4, k5).
- It needs a use as an indexed base in a loop: an address put first only
  for a loop's hoisted value (NOGLHLOOP) keeps its place (mod
  rpt_send_queued was lost without that).
- An index held in a temporary (a hoisted row `.lh`, a kept scaled index)
  is taken as the local's: whose it is is not known there. Without that
  the corpus af_load_lists was lost (`AFL[0][i]` through `.lh`).
- Tried and rejected: the same for an address read through in its loops
  (parse_cmd, `i < i_str`). It did not win parse_cmd and lost calc_crc8
  and pop3c_getstate on ext and four to seven mod functions (msg_get,
  timer_start, sq_msg, sq_start_data and more).
Gains on ext (base fa95111): -O 1 692 -> 693 (write_spi_reg), -O 4 618 ->
619 and -K SPEED 618 -> 619 (receive_line_echo), -K SIZE 662 -> 664 (both).
-O 0 846 and -O 3 642 are unchanged (write_spi_reg at -O 3 now differs
only in label numbers from an earlier function). Nothing is lost at any
level, the mod lines are clean and the library match is unchanged.
Open, from agent 92's group of 17 (none of the rest is this rule):
- Gold counts a local that is later forwarded away (`x = R9; T3 = x;` in
  a later loop, ag105_h h5, ag105_k k2, k3, k8). We drop such a local
  before ranking, so the address still goes first.
- receive_line_echo -O 1: the address is gone now, as in gold, but
  `line_buffer[i--] = 0` takes a dead local's register or a free RW2
  (MOVEA) where gold takes RW4 (`MOVW A, #sym; ADDW RW4, A`). The same
  happens without any kept address (ag105_q q1, q2).
- arp_manage: NOG2X wrongly holds the address back (three heavier locals,
  gold gives qstruct RW0, the address RW1, i RW2, j the frame). With
  NOG2X=1 only a `continue` branch target differs. The corpus shape that
  NOG2X was made for (two counters) needs it, so it is left.
- bootpc_run: gold folds the constant index of `net_buf[8 + i++]` through
  the run of stores (offsets from the address). We have no such folding.
- DIOv2 and PIN main: the addresses of inlined functions (gold RW7 in one,
  none in the other). ReadAdc: an extra copy `MOVW RW2, RW0` and `ZEXT`.
- parse_cmd x3: the address (`i_str`) is read in the loops' tests, so the
  rule does not apply (see above), and gold still gives `i` and `j` RW0
  and RW1 and keeps no address.
- CreateAndSend_Pkt_UART0: no loops; gold keeps `tx_pak_uart` in RW1 and
  the parameters differently, ours keeps none. Not probed.
- CyclicModules, OWSearch, ObrCmd, ObrCmd_R, DriverNDD and DriverCanOpen:
  the frame and the locals differ first. Not probed.
## Agent 103: leading exits' labels, while continues, dead stores before a return, volatile steps' rows (2027-01-02, probes pa103 ag103_*)

- NOLEADEXIT (codegen.rs loop, -O 1 and -K SIZE): a stepped loop's body
  led by `if (c) break;` or `if (c) return;` (no && or ||) with more after
  it: no step label before the body (its number given back), the step's
  label taken at the first continue or after the body, and the break's or
  return's label numbered after that if's own two (then and end; a placeholder
  renamed once the arm is done). A returned value: the then's label first. The
  body's last an if without an else falling through: its end named as the
  step (ag103_p p2). Not a body ending in an if without an else left by its
  arm (`... if (c) return x;`): numbered as before (ag103_s s1-s3, s5,
  ag103_r r2; lib strchr, strncmp in COMPACT and LARGE). Gold probes
  ag103_p p1-p20, ag103_q q1-q9, q11, ag103_r r4, pa100 ag100_g, ag100_h
  h2-h5, ag100_k k1, k2; ext CAN.c onCANReceive_0/1.
- NOWHCONT (codegen.rs, -O 1 and -K SIZE): a while loop's continue jumps to
  the test's own label; the continue's label, still numbered, is dropped when
  only markers lie between the two (ag103_w w1-w4, ag103_q q10, ag100_h h6).
- NOLCDEADRET (opt.rs local_const1, -O 1 up): a store to a local of a
  constant, or of plain locals and constants (+ - & | ^ << >>), followed in
  its block only by statements that neither read nor write the local and are
  left only by running on or by a return (no goto, label, escaping break or
  continue), then by a return not reading it, is not counted as a write: the
  local's one other store is then propagated. The store's own left side is
  left alone. NOLCDRQ: only expression statements between. NOLCNOTK: an empty
  if (no else) whose test became `!k` is folded as a written constant's, so
  the loop's closing line stays before it. Gold probes ag103_c c1, c4,
  ag103_d d1-d3, d6, d8, ag103_e e6, ag103_f f2, pa100 ag100_c c1; ext sdo.c
  writeNetworkDict's `SDOFound` is gone now.
- NOKRETL (opt.rs inverted branches): NOINVRETK's return jump out of a loop,
  the return on lines of its own (`{ x = 1; return; }`): all the arm's lines
  kept after the inverted branch (ag103_e e1-e3, ag103_d d8).
- NOLHNB (opt.rs allocate_w0): near data, with calls: a hoisted load (`.lh`)
  over a call, read in a loop, before a named byte local: the load RW0, the
  byte RW1; a word local keeps RW0 (ag103_b b1, b3-b5, b7, not b2, b6;
  ag100_a a1).
- NOFLDIDV (opt.rs allocate_w0): near data, a row's scaled index (FLD_S) that
  a volatile member's `++` or `--` is addressed by does not go to RW4/RW5
  first (`INCW @RWn+sym` wants RW0-RW3). NOFLDIDW: such a scaled index goes
  before any entry weighing less, or as much and last read earlier (a
  parameter's stand-in aside); a member temporary (FLD_T) a volatile `--` is
  addressed by goes after those weighing more, not after a parameter's
  stand-in. Gold probes ag103_x x1, ag103_y y1-y4, pa97 ag97_w w1-w6; ext
  can.c CAN_ReceiveMessage (its own code now matches at every level; the file
  still counts it as differing through the next function's `._FPARAM`
  register line, CAN_SendMessage's) and CAN2_SendMessage.
Ext (base c2265f2): -O 1 692 -> 695, -O 3 636 -> 637, -O 4 612 -> 613,
-K SIZE 662 -> 665, -K SPEED 612 -> 613, -O 0 846 unchanged
(onCANReceive_0/1 at -O 1 and -K SIZE, CAN2_SendMessage at every optimised
level). Nothing lost, mod unchanged, corpus unchanged at every variant.
Open:
- writeNetworkDict: SDOFound dropped as gold does, but gold hoists the whole
  invariant row `line * 40 + bus_row` (line an addressed byte local in the
  frame) out of the copying loop into RW2, j in RW0; ours hoists only a copy
  of the bus row's `.cse` and computes the rest in the loop.
- CAN_SendMessage: gold keeps NumCan's stand-in in RW2 and spills something to
  a 4-byte frame; ours differs in which values get registers.
- Gold's reaching-definition propagation goes further than NOLCDEADRET: a
  call's value stored before a return (ag103_d d4, the store kept), `x++;
  return` (d7: gold drops the local, ours folds the test but keeps it), a
  dead store in one arm of an if-else (d9), `found = 1; return found;` (d5).
- ag103_c c8: an empty if-else on a propagated local: a label and a line.
- ag103_x x2, x4-x6, x8 (non-volatile rows): gold keeps a member's value in a
  register across the `--` through `DTB:@RWn+sym`; ours not (code).
- A loop without a test led by `if (c) break;` (ag103_r r1, r3): gold
  numbers the break after the if's two as with a test; ours mid-if there
  (NOAWBF keeps brk_first off).
- ag103_p p19 (`if (a || b) continue;` after a leading break) and do-while
  continues at -O 3 (ag103_w w6) differ in code, not numbering.

### Agent 106: calls and reads the flow did not see; unrolled-loop bounds (2027-01-02, probes pa106 ag106_*, csh83)
Every place deciding "leaf" or "no call over this range" was checked. The
allocator's ~95 readers (across_call, the leaf tests, NOX45CALL,
NOINCALL45, NOLLEAFRL3 and the rest) all read the flow's `call`, `uses`
and `live_out`, so the flow is the one place to mend. Codegen's `fn_leaf`
counts user calls only, but guards only statement-local RW4 temporaries,
which check_rl2, bankchk's over_call and ALLOCCHK catch. NOUCLEAF and
NOCALLEDLATE rank only. `.uc` trip counts sit in the tree and are seen.
What the flow missed, and the rules:
- NOUXFLOW: -O 4 and -K SPEED kept products (`.ux = x * k`, set at the top
  of the first copy out of the tree, UNR_SETS) get a flow node of their own
  ahead of the body, with their reads, sets and MULL/MULUL calls. WRONG CODE
  before: a local read only by such a set (`iw * 5`) was taken for dead and
  its register handed to the inner counter (csh83 u10); two long products of
  one copy were never set and both got RL0 (csh83 u12). About 30 of 200
  ag106gen programs were wrong in every model at -O 4 and -K SPEED, and so
  was master.
- NOUXLFRAME: a long `.ux` stays in the frame, as gold keeps it (mod kernel
  key_read at -O 4 and -K SPEED, which was lost once its set was seen).
- NOHLPPOW2: a signed long `/` or `%` by a power of two calls DIVL or MODL in
  our code too, so helper_op now counts it as a call (csh83 u5, u6).
- NOWPDSHIFT: a near pointer difference divided by 2, 4 or 8 at -O 1 and up
  is ASRW, as gold does (it was DIVW); refs() now leaves it uncounted, as
  NOPDIFFSH does for the far ASRL (csh83 u9).
- NOOVJMPTAB: bankchk's live_over follows a `JMP @A` into the labels of its
  `.DATA.H` table, where liveness used to stop (a checker gap; no failing
  case was found).
- NOUCTESTW: -O 3 and up, in a loop unrolled with a counted trip (`.uc`), a
  test bound that the step leaves alone and the body reads is not weighed at
  the test (the copies count `.uc`). i2c_Func.c LowDensSequentialRead and
  HighDensSequentialRead get `data` before `numbytes` at -O 3. A bound read
  only by the test is weighed as before (Uart.c puts).
Gains: ext -O 3 659 -> 662. Other levels and mod are unchanged, with no
losses. The corpus and library results are unchanged, file for file.
Fallbacks over 200 mixed programs, 100 longgen and 200 ag106gen, in four
models at five levels: HOLD/PLAIN 6345 -> 6313, SIMPLE 3099 unchanged
(fewer finished-code catches now that the flow sees the MULLs).
Left open:
- WriteFlashBuff at -O 3 and up: a far pointer parameter's stand-in is
  ranked ahead of a DWORD's heavier one, so RL0 goes to the pointer.
- The i2c reads at -O 4 and -K SPEED: gold makes `numbytes - 1` in each copy.
- csh83 u5 in COMPACT and LARGE at -K SIZE, -O 4 and -K SPEED falls back to
  SIMPLE: a MODL result held in RL2 while DIVL needs RL2.
- A long sum of many MULLs falls back to SIMPLE even at -O 0 (ag106_f g3).
## Agent 108: an addressed local's row hoisted, reaching constants before a return, leading breaks (2027-01-02, probes pa108 ag108_*)

Base c84049c. Rules, each with its flag:
- NOLHXADDR: loop_hoist treats a read of an addressed plain integer local
  (in the frame, not volatile) as a memory load, so an invariant row built
  from it (`line * 40 + bus_row`) is hoisted, any call or store through a
  pointer in the loop stopping it. Ext sdo.c writeNetworkDict (both copies).
- NOLHRPS (-O 1, functions with calls): a hoisted row not across a call,
  read once at loop depth 1 or more, goes before a parameter's stand-in
  across a call weighing less than twice as much (ag108_m m1 yes at 19 vs
  11, m2 no at 23 vs 11). A row read three times keeps the old order (mod
  af_demote_freq, af_heard_reset).
- NOLCDRCALL, NOLCDRRET, NOLCDRINC, NOCKNDEAD (with NOLCDEADRET): a store of
  a call's value followed by a return is not counted as a write, so the
  local's one constant store is propagated while both stores are kept
  (ag103_d d4); `x = k; return x;` returns k, that store dropped, the
  initialising store kept (d5); a dead `x++` before a return not reading x
  goes (d7); a byte local left with no reads after NOCALLKEEPN's narrowing
  is emitted as "A, 0" (ag108_n n7).
- NOLCIFK (-O 1 up): an if-else one arm of which only returns while the
  other sets a plain local to a constant once: that constant is read after
  the if (up to its next store; not at all if a later store exists, t6),
  the arm's store kept, two-constant tests decided (ag103_d d9 from 11
  lines to 1, ag108_t t3-t5 exact).
- NOLEADAW, NOLBRKLREC: a stepped loop with no test led by `if (c) break;`
  numbers its break label after the if's labels, as with a test, and drops
  the for line after the back jump when the body ends in an if or has a
  continue (ag103_r r1, r3; ag108_s s1-s5, s7, s8 exact at -O 1, -K SIZE).
Ext: -O 1 696 -> 698 (writeNetworkDict twice), other levels unchanged; no
LOST; mod, corpus and the library match unchanged.
Open:
- ag103_d d9 and ag108_t t1, t7: one extra `._LINE` for a decided `if`
  with no else (ours holds the line for the function's end); t2 (a true
  test) numbers two labels fewer than gold.
- ag103_c c8 / ag108_c c1-c4: an empty if-else after an if that returns:
  gold gives it two labels and no line; ours one label and a line.
- ag103_x x2, x4-x6, x8: gold keeps a member's value in RW1 across the `--`
  and addresses the row through `DTB:@RW2+sym`, expanding `--` as load, add,
  store; not attempted.
- ag108_k k7-k12: the `&line` address temporary gets RW0 in ours, RW7 in
  gold.
- csh83 at -O 4 (u10) is wrong in every model on the base binary too
  (agent 106's file, not touched here).

## Agent 107: a step's old value after the others, continue targets, io bytes shifted, no pointer copy at -O 4 (probes pa107 ag107_*)

- NOPILAST (opt.rs allocate_w0): a step's old value `~pi` (`t[i++] = v`,
  cse_postidx) kept over no call, in a function with calls, is ranked
  after all the others and takes RW0, RW1, RW4, RW5, RW2 in that order,
  none that a named local holds anywhere, live there or not. So RW1 when
  only `i` holds a register (ag107_d v1, ag107_c u2, ag107_e w5), RW4
  when RW1 is a named local's even though RW2 is free (ag107_c u1, u3,
  u4, ag107_e w4, ag107_b t6; ext uart.c receive_line_echo). A byte
  call's widened value a named word only copies (NOBCVAN's) is no named
  local's (w5). Not one that a kept global's address meets (that stays
  NOIXGADDR's: Terminal.c build_cmd was lost without this). NOPIO3: -O 3
  and up too. NOPIFAR: near data only; in far data the old value in RW0
  or RW1 met the RL0 addresses and the function was made again plainly
  (generated ca114590 f1, ca114592 f4 in the fallback count).
- NOIDXSTRUNS (finalize_regs, NOT4IDXST): several such copies that share
  RW4, three lines each, all get `MOVW A, #sym; ADDW RW4, A`. Without it
  RW4 used twice was moved to RW2 (`MOVEA`, `DTB:@RW2`).
- NOGTWOLW (NOG2X narrowed): the pair's member that is referenced between
  the address's reads must weigh more than the address's loop weight and
  must not be a pointer. In ext arp.c arp_manage, `j` (12) is lighter
  than `aenext`'s address (24) and `qstruct` is a pointer: gold gives
  qstruct RW0, the address RW1 and i RW2. The corpus af_store_freq (`i`
  283 against 58) still yields.
- NOTAILCNT (codegen, beside NOCONTTAIL): the last if of a for's body (no
  else), or the last if of that if's arm, followed down the chain, whose
  arm leaves by a return or a break and holds a continue, has the step as
  its false target too (ag107_j j2-j5, ag107_i i1; arp_manage's
  `ARP_FIXED_IP` test). Gold keeps a label of its own when that if's arm
  holds no continue (j1, ag107_h h1-h4, ag107_f c1). NOTAILCO3: -O 3 and
  up too.
- NOCTOPENLN: at -O 1, in a for left by a continue whose body ends in an
  open if (or in NOTAILCNT's own if), neither the body's closing line
  nor the loop's line goes before the continue's label (ag107_f c4,
  ag107_g c9; `L_77: L_73:` with nothing between).
- NOIOSHL8: at -O 1 and up, a volatile or I/O byte shifted left by 8 gets
  ZEXT before the SWAP, as at -O 0 (NOVOLSHL8B), either sign (`MOVX`
  then ZEXT; ag107_l l1, l2, l4, l5). A plain byte gets none (l3).
- NORMWO4: at -O 4 and -K SPEED, no copy of a pointer local into RW4 for
  an operation in place through it (neither NORMWCOPY's nor
  rmw_ptr_copy's): `DEC @RW0+3` (ag107_n n1, ag107_i i1; arp_manage at
  -O 4). At -O 1 and -O 3 gold still copies.
- Debug aid: DBGG2X=1 prints NOG2X's heavier locals.
Gains on ext (base c5167bd): -O 1 693 -> 695 (receive_line_echo,
arp_manage), -O 3 659 -> 661 (the same two), -K SIZE 677 -> 678
(arp_manage), -O 4 635 -> 638 and -K SPEED 635 -> 638 (arp_manage, and
NORMWO4's tcp.c tcp_close and udp.c udp_getsocket). -O 0 846 is
unchanged. Nothing is lost at any level, the mod lines are
clean and the runtime library per-file results are unchanged.
Open:
- bootpc_run: gold folds the constant index of `net_buf[8 + i++]` through
  the run of stores, and it also differs in the switch (gold merges the
  `BOOTPC_STATE_REPLY_GET` case into the default), in `CMPL A, RL0`
  against a memory operand and in a word kept in RW4 for two stores.
  Too many separate causes to take on here.
- ReadAdc: the ZEXT is fixed (NOIOSHL8). Left: gold keeps `&TimerSpi` as a
  kept address in RW0 for the loops and, in each arm, copies it to RW2 for
  the straight-line `setTimer` calls (ag107_m m1). With one arm (m2) gold
  keeps no address at all and only orders the block copy and `ret` the
  other way round from ours (RW1/RW0).
- CreateAndSend_Pkt_UART0: the inlined CRC's frame slots and
  `tx_pak_uart` in RW1 with `@RW1+k` stores (gold LINK #4); not probed
  further.
- In a leaf function gold gives the stepped index RW5 and its old value
  RW4 (ag107_a s1, s8); ours gives RW0 and RW2. `p[i++] = 0` through a
  pointer in the frame: gold adds the pointer into the copy's register
  (`ADDW RW1, A`); ours goes through A into RW4 (s4).
- ag107_d v2 at -O 3: gold drops `j` (its value is known, 0 and then 1),
  so RW1 is free for the old value; we keep `j` in RW1.

### Agent 109: far pointer against long stand-ins, unrolled copies' kept values, the -O 3 row sum, implied while guards (2027-01-02, probes pa109 ag109_*)
- NOUCTWSET (opt.rs allocate_w0, NOUCTESTW's bound list): a bound the
  loop's body sets (`while (len > 15) { ..; len -= 16; }`) is weighed as
  before. Agent 106's rule had swapped tcp.c tcp_check_cs's parameter
  registers (ipframe RW2, len RW1 in gold), whose records fall in
  tcp_getfreeport's chunk: that function was lost at -O 3 against master.
  The i2c reads keep their gains.
- NOFPLPW (opt.rs allocate_w0, after the sort, -O 3 and up): a far pointer
  parameter's stand-in ranked ahead of a long parameter's stand-in (by
  NOFPFIRST) yields to it when the long is heavier, or of equal weight and
  the later parameter's (gold probes ag109_a a1-a6, ag109_b b1-b6: 5 against
  5, the later one RL0; 6 against 5, the heavier). flash.c WriteFlashBuff
  (and Flash_sector_erase, label drift) at -O 3, -O 4, -K SPEED.
- NOUYKEEP (codegen.rs unr_cse, -O 4 and -K SPEED): in an unrolled body,
  any value of plain locals the body leaves alone and constants (`n - 1`,
  `k + 3`, `k & 7`, `k << 2`, `k * 2`, `k - m`, a long's `k - 1`) is made
  once at the top of the first copy into a `.uy` temporary, which takes a
  register as any temporary (gold probes ag109_d d1-d6, d8, ag109_e
  e1-e13, f1-f4, f6); a global's is made in each copy (d7). NOUYFV: so too
  in a loop counted to a variable (the usual case), whose copies left over
  work the value out again from its own expression (UNR_ORIG), as gold
  does. The operands' casts are part of the key. `.uy` is in NOINNERDEF's
  list. i2c_Func.c LowDensSequentialRead, HighDensSequentialRead and
  HighDensByteRead's records at -O 4 and -K SPEED.
- NOSUMLH3 (opt.rs, the two-product row CSE, -O 3 only): a row sum that a
  loop's hoisted row copies (NOSUMLHK) is set whole, `.cse = a*k + b*j`
  (first product in RW4, then `ADDW A, RW4; MOVW RWn, A`), not made in
  place; without such a loop it is still made in place (gold probes
  ag109_h h1, h2, ag109_i i1-i4). NOBCLHO3: NOBCNTLH (the byte counter
  RW1, the row RW0) at -O 3 and up too. sdo.c resetSDOline at -O 3 in both
  projects. Agent 104's NOCSELH45 widening is not wanted: with it the row
  goes to RW2 and the stores through it.
- NOIMPKW, NOIMPKLN (codegen.rs, -O 3 and up): a while that leads an if's
  arm whose test implies its own (NOIMPKN, now for whiles as well as fors,
  noted in stmt_t too since arms do not all pass through stmt_x) gets no
  guard and no line of its own; NOIMPKV: an unsigned variable tested alone
  implies it is at least one (gold probe ag109_j w1, w2, w4, w5). The two
  extra `._LINE` at bootloader.c SendCanBuf's nested while are gone.
Ext (base 9b8f89e): -O 3 663 -> 668, -O 4 636 -> 642, -K SPEED 636 -> 642;
-O 0 846, -O 1 696 and -K SIZE 680 unchanged; none lost at any level (and
none against master at -O 3); mod unchanged, no LOST lines.
Open:
- SendCanBuf at -O 3 up: `len` still takes a stand-in (RW2). Gold leaves it
  in the frame, keeps the stored `msg.len` in RW4 for `len -= msg.len` and
  the for's guard, then hoists `msg.len` into RW2 after the guard; our late
  pass makes no `.lh` for it.
- ag109_e e2 and similar, fixed-trip unrolled loops: gold gives a pointer
  parameter read in each copy a stand-in (RW1, the counter RW6); the
  stand-in count does not multiply a fixed unroll's reads as NOPGUARD does
  for counted-to-a-variable loops.
- resetSDOline at -O 4, -K SIZE and -K SPEED: gold makes the row in place
  in RW1 and stores through `MOVEA RW4, @RW1+sym`.
- The -O 3 misses exact at -O 1 not reached: setNodeId, masterReadNodeState,
  buildPDO, sendPDOevent, Getch2, CanSendMsg, CopyLoaderToRam,
  CAN_GetRxBuffer, receiveMsgHandler, ResetCan, CRC, write_spi_reg,
  upcase (label drift from Inputhex, not exact at -O 1), PUL main, dhcpc_*,
  ip_checksum_buf, pop3c_parsestat, bufsearch, tcp_check_cs, tcp_poll.
## Agent 110: decided ifs' lines, empty if-elses after a return, a local's address passed twice, frame-kept rows (2027-01-02, probes pa110 ag110_*)
- NOEHJTOP (-O 1): after an else that returned, a join label jumped to
  already is not taken as a label fallen into, so the decided `if`'s line
  is not held a second time (ag108_t t1, t7, ag103_d d9 exact).
- NOLITLIVEJ (-O 1): a true constant `if` with no else whose arm follows a
  jump or a used join label: the arm's first label takes that join's name
  and the held line is dropped (ag108_t t2; ag110_w w7, w8, u1, v7).
- NOEIELAB (-O 1, not -K SIZE): an empty if-else on a pure test, no
  pointer read, straight after an if whose end label sits just before it:
  that label is renamed to the new one and no line is given (ag108_c c1-c4,
  ag103_c c8, ag110_e e2, e3, e7, e8).
- NOCOMMASET: a test whose left side is a comma of temporary sets is made
  as a value compare like NOCOMMACOND (ext getReadResultNetworkDict's
  NCC compare; registers there still differ).
- NOCSEARX (-O 1): an address temporary holding `&x` of a local scalar,
  read only as a call argument, two or more times, all in the body's own
  statements (none inside an if or loop), joins the NOAREXCL last group and
  takes RW7 (ag108_k k7-k12, ag110_l l3-l5, ag110_l2 k7). Not for a value's
  stand-in (pa60 a7), an array's address (pa44 c6; mod lcd functions), or
  when a use sits inside an if (ext sendSYNC, writeNetworkDict).
- NOHOIST7 (-O 1, not -K SIZE): a loop's hoisted row value (`.lh`) does
  not take RW7 while RW6 is taken and no pointer walk is in play: it stays
  in the frame (ext initCANopenMain exact; ag110_n n5, ag110_p p6 closer).
- NOSTAND67 (-O 1): a named local does not take RW6/RW7 beside a
  parameter's stand-in in the other; ag110_h2 hd4 now matches gold's
  register set (`add` in the frame); an A reuse across the loop label is
  left.
Ext: -O 1 698 -> 699 (initCANopenMain), other levels unchanged; no LOST;
mod, corpus and the library match unchanged.
Open:
- ag103_x x2, x4-x6, x8 (a member's value kept in RW1 across `--`): not
  attempted.
- The largest ext -O 1 group is still allocation: ours uses RW6/RW7 where
  gold pushes fewer registers or keeps values in the frame (heartbeatMGR,
  proceedPDO, proceedSDO, Terminal, ObrCmd, process_udp_in, udp_send,
  f_can_send and others); probes ag110_o, ag110_p show gold's choice
  depends on more than loop depth.
- getReadResultNetworkDict: gold makes the 2-D row in two registers (b*68
  in RW1, the sum in RW0) where getSDOerror uses one in place; the rule
  between them was not found (ag110_r r1-r3 show it for tests on the row;
  r4, r5 use one register).
- Six ext misses are only the next function's `._FPARAM` register line.

### Agent 113: an unrolled body's kept values live over the whole body (2027-01-02, probes pa113 ag113_*, csh84)
- NOUXTHRU (opt.rs, the flow's For): WRONG CODE at -O 4 and -K SPEED. An
  unrolled body's kept values and products (`.uy = k & 7`, `.ux = k * 6`,
  NOUYKEEP's and NOUXFLOW's) are set once at the top of the first copy and
  read in every copy, but the flow holds one body, with the set on the node
  ahead of it: each value was live only up to its last read in that body.
  A value read at the body's start had its register given to later
  temporaries of the same copy (fl2 f8189 f1: `.uy = k & 7` in RW6, then
  `g[k & 7]`'s element and a `?:` sum's first half in RW6, the next copy
  indexing `g` with them). The step node now keeps the sets' values live
  (a `keep` list, added to the liveness only, not counted as reads, so no
  weight changes), so they meet everything in the body. NOUYKEEP=1,
  NOGTWOLW=1 and NOUXFLOW=1 each only hid it by moving registers; none of
  those rules is at fault. In f8189 f1 the value now goes to the frame, as
  gold keeps its `(k & 7) << 1` (`@RW3+-2`).
- Stress: ag113gen.py (pa113; unrolled loops at constant and variable
  trips, some in an outer loop, reading `.uy`/`.ux` values early, then many
  temporaries, `%` calls and kept global addresses, with continues): seeds
  120201-120500 in four models at -O 4 and -K SPEED, 78 of 2400 wrong with
  NOUXTHRU=1, none now; 120201-120300 at -O 0, -O 1, -O 3, -K SIZE all
  right; agent 106's ag106gen 120501-120600 at -O 4, -K SPEED all right.
- csh84: the reduced cases (u1 `k & 7` in SMALL/MEDIUM, u3 a word product
  and `(k + 3) & 7` in COMPACT/LARGE; u2 `(n - 1) & 7` in a loop counted to
  a variable).
Ext, mod, the corpus and the runtime library results are unchanged file for
file at every level; fallbacks unchanged.
## Agent 111: bootpc_run's constant index, constants past loops, RW4 shared by temporaries (probes pa111 ag111_*)

All of these match gold on the pa111 probes. On ext, bootp.c bootpc_run
now matches gold line for line at -O 1 and -K SIZE. The gate still counts
it as a miss, because its chunk holds the next function's header and
bootpc_eventlistener's `dlen` stays in the frame (gold: RW2). That is an
allocator choice of which locals get registers, left alone here.
- NOPIKOFF (cse_postidx): `net_buf[8 + i++]` as well as `net_buf[i++ + 8]`
  and `t[i++]`, where the step is the left operand of `&t + 8` (ag111_e e2,
  e5, ag111_b b1, b2).
- NOPKADDR (subst_x): an offset that became a constant, added to
  `&t + k`, is folded into `&t + (k + c)` (ag111_c c2, ag111_b).
- NOSWRETT (break_cases): in a switch that is the function's last
  statement, `return;` counts as a break for the case trimming
  (ag111_f f1, f4; bootpc_run `case BOOTPC_STATE_REPLY_GET: return;`).
- NOFPRVK2, NOFPRVKN, NOFPRVKB (codegen For, beside NOFORPREV): a for
  with no init takes an earlier setting that the test is known to pass
  with, if nothing after it touches the variable or calls. That setting
  is either the statement before last, one further back (as NOWPREVN's),
  or the last two of a `~pi` block. At -K SIZE the block's last statement
  is the setting itself (ag111_h h1, h4, ag111_e e5, ag111_t t2, ag111_s).
- NOLPKEEPK (propagate): a local's constant that no part of a loop sets
  (init, test, step or body) is still known after the loop, with no label
  or goto inside it. At -O 1 the store is kept, as after an if
  (NOIFKEEP1's crossed line) (ag111_j j1, ag111_d v2 at -O 1 and -O 3).
- NOCSGMUE (flow): cse_gmem's `.csgm` set in a test's first operand is not
  live into the node, so it is not live back to the entry over a switch's
  other cases (ag111_l l3, l5).
- NOCSGM45 (allocate_w0): one long `.csgm` is not counted as a long for
  NOLONGNO45 and NOLONG012, so the words still get RW4 (l3, l5). With two,
  the rule stays as before (tcp.c process_tcp_in was lost otherwise).
- NOBLKIXSTEP (nodes_est): `x++` added to an address is one node fewer.
  With this, the calibration runs pa111 cal calA (`t[8 + i++] = 1`),
  calB and calF fill at 43, 51 and 51 stores, as gold does.
- NOTSWR1G: a switch's unread temporary takes RW4 first when RW1 is a named
  local's and RW0 a kept address's (bootpc_run).
- NOCTNAMED45: in a function with calls and a named local, a `.ct` that is
  only a plain copy of a word member or global takes RW4 and RW5 first
  (ag111_r r3, against r1 and r4). A masked or tested copy stays low (mod
  md_rx_hw, sbus_step).
- NOT4MANY (finalize_regs): VW4 holding two or more temporaries and no
  named local stays in RW4 when every read follows its own `MOVW VW4, A`
  with no label, call or code RW4/R0/R1/RL2 in between. Without it the
  word was moved off RW4 as "busy". Applied to named locals, it lost mod
  bcd_to_bin.
- NOLUBONE (finalize_regs, long placement): a long temporary with a single
  setting may also take a high local's pair where the local is not live
  by flow, as NOLSEGUB already allows for several settings (bootpc_run's
  shifted long in RL2).
- Debug aids: DBGLIVEOUT=1 prints each flow node's defs, uses and live-out
  set in allocate_w0. DBGA's LONG line names the RW0/RW1 holders that a
  long interferes with.
Open:
- bootpc_eventlistener: see above. At -O 3 and -O 4 gold also unrolls
  bootpc_run's `for (; i < 300; i++)` three times from the known 39.
- ag107_a's leaf RW5/RW4 reaches no ext function (no gold `MOVW RW4, RW5`).
- ReadAdc (ag111_m = ag107_m): the order of a kept address against a named
  local (RW0/RW1), an unsolved allocator order. Not attempted.
  CreateAndSend_Pkt_UART0 was not attempted either.
- ag111_t t3: a global read earlier in the block keeps the entry jump
  (NOBLKRD), where gold skips it. ag111_e e1, e3 and ag111_h h2, h3: a
  reload `MOVW A, RW0` after the loop that gold keeps.

### Agent 112: bit-field pointer copies at -O 4, endless loops' first label, hoisted member reads at -O 3 (2027-01-02, probes pa112 ag112_*)

- NOBFLQ4 (opt.rs, the `.lq`/`.lv` pair for `p->m = a && b`): the bit-field
  form -K SIZE had (NOBFLQK) at -O 4 and -K SPEED too (gold probe ag112_c
  f3, f4, f7). appLED.c LED_POS_1 to LED_POS_5 at -O 4 and -K SPEED.
- NOPBFST (opt.rs cse_params, the NOPRMW2 walk): a pointer parameter through
  which a bit-field member is stored from a computed value (not a
  constant) counts a read-modify-write, the other bits being read first
  (gold probe ag112_d f1, f2, f4; f5, a constant, not). No ext change on its
  own; LED_START's remaining difference is a scratch register (RW1 for
  gold's RW5, the dead `.lv` register reused).
- NOIFNEVAL (codegen.rs, NOFORIFNE's doubled line): not after an if whose
  arm loads a value before its jump to the end (`return 0xFF;`): there the
  endless loop's line is once and nothing comes ahead of its top (gold
  probes ag112_s f1, f2, f8, ag112_q f1); an arm that is only a jump keeps
  the line twice (mod kernel.c msg_idle).
- NOAWPRELAB (codegen.rs, the -O 3 for arm): an endless loop (no test)
  with code set ahead of its top (its hoisted values), just past a label
  or run of labels: the loop's own first label number (label_n at the
  statement) takes their place and their jumps (gold probes ag112_u,
  ag112_t f1, f3, ag112_w, ag112_o f8). A `while (1)` made a for
  (NOW1FOR) has its hoisted set as the statement before it (w1_pre, the
  statement's expr_at); its line, given by that statement too, then comes
  once (ag112_y against ag112_z). pdo.c buildPDO at -O 3, -O 4 and -K SPEED
  in both projects.
- NOLHMPO3 (opt.rs loop_hoist_x) and NOKMEMO3 (opt.rs cse_lhprev, codegen.rs
  pending_lh): at -O 3 (not -O 4 nor -K) a member read in a loop is hoisted
  as at -O 1, and the member read kept just after its store (NOLHPMEM) is
  made too; the hoisted value is then set past the guard from the member
  itself (LH_PMEM_SRC), the guard reading the kept value (gold probe ag112_g
  f1). SendCanBuf at -O 3 is left with the registers only: gold gives the
  hoisted `msg.len` RW2 and `len`'s stand-in RW6, ours the other way round
  (weights 11 and 22; NOLHRPS's -O 1 rule would put the hoisted value
  before `buf`'s stand-in as well).
Ext (base 2689b43): -O 3 670 -> 672, -O 4 645 -> 652, -K SPEED 645 -> 652;
-O 0 846, -O 1 700 and -K SIZE 681 unchanged; none lost at any level; mod
unchanged, no LOST lines.
Tried and dropped:
- Each of the 83 -O 1-only allocator gates widened to -O 3 and up alone
  (agent 104's method): none gains an ext function; 14, 23, 35, 43 and 48
  lose.
- Weighting the reads in a fixed-count unrolled loop's body by its copies
  (the Send_Pkt/Getch2 record): broke Uart.c puts and others.
- -O 4 and -K SIZE, a word sum of two computed operands made right first
  (gold does so in ag112_sf f2, f4-f8, ag112_se, ag112_sd loops, the
  cheaper operand first at the top): no ext gain and 17 mod functions lost
  (af.c af_heard_clear: `bank * 20 + i * 4` is made left first). The rule
  gold follows is not found yet.
Open:
- resetSDOline at -O 4: besides the operand order above, gold keeps the
  row (a `.cse`) off the loop counter's register (ours shares RW0, the
  ranges not meeting), so the stores go through `MOVEA RW4, @RW1+sym`;
  the same shape differs at -O 1 in ag112_sl g1-g4 and ag112_sm h3-h6
  (a named local live across a branch or a loop), not when the local lives
  in one block (h1, h2).
- An if with an else whose then arm returns, before an endless loop:
  the else label one lower than gold's (ag112_q f6).
- `while (1)` / `for (;;)` returns inside the loop body: an extra
  `._LINE` pair (ag112_r f2, f3, f7; ag112_s f4).

### Agent 114: a register operand first, late parameter stand-ins, a switched stand-in's weight (2027-01-02, probes pa114 ag114_*)
- NOADDRVL (codegen, NOADDRV2's pick): `x + y`, x a word local in a
  register on the left, y a plain local or parameter in the frame: x read
  first, y added (`MOVW A, RW0 / ADDW A, @RW3+8`), as gold does in and out
  of loops; at a loop's top with A holding x from the test, `ADDW A, @y`
  alone (ag114_d d1, d2, ag114_e e1, e3, e7, ag114_f f1-f3, ag114_a a1-a3;
  ext i2c_Func.c HighDensPageWrite `data[i+add]`). The frame operand
  first stays for y on the left (e2, d3). At -K SIZE gold reassociates
  `i + n + count` as `n + count + i` (ag114_e e3): left.
- NOPSSWW (the allocation order): two parameters' stand-ins live across
  calls, one switched on: its case compares count as reads, the heavier
  first (ag114_i i1; ext ip.c process_ip_out's byte `pcol` in RW2 ahead
  of `len`).
- NOPSLATE (codegen's retry, cse_params): a stand-in never written that
  finds no register from entry is set again late, at the start of the
  straight run of expression statements after a loop that holds its first
  read (no goto in the function), where the loop's registers are free
  again (ag114_i i1, i2, ag114_l l1-l4, ag114_m m1-m8, ag114_n, ag114_o;
  ext process_ip_out's `len` after the hardware-address loop). All levels
  from -O 1 (the probes match at -O 3, -K SIZE, -O 4 too). The copy
  (marked `\0pslate` for param_direct) goes through A when A is read next,
  the load before the next statement's line and the copy after it (l4);
  else direct, before that line. NOPSLNG0: with a long parameter still read
  from the frame after the copy it takes RW1, not RW0 (m1 vs m6, n1-n6,
  o1, o3, o4; why is not known).
- NOMOVLAH (param_direct, NOPDAH): an entry copy whose next instruction is
  `MOVL A, ...` is not kept in A for a later `PUSHW AH`: the long load sets
  AH itself (ag114_k k1, ag114_j j1, j2; was `MOVW A, RW0` left before it).
- NOLHO1LF (the register list): at -O 1, not -K SIZE, a loop's hoisted
  value (`.lh`, not a pointer's read value) in a leaf takes RW6/RW7 too,
  NOLHLEAF012 kept for the rest (ext MB96F330 init.c initCANopenMain's row
  products in RW6 beside i, j, k in RW0-RW2; NOLHLEAF012 off everywhere lost
  ext util.c ctobits at -O 1/-O 3, corpus af.c at -O 3, -K SIZE, mod af.c
  at -K SIZE, -K SPEED).
Ext: -O 1 701 -> 703 (HighDensPageWrite, MB96F330 initCANopenMain); other
levels unchanged; no LOST; mod and the corpus unchanged.
Open:
- process_ip_out: gold puts the late copy after the next statement's line
  (a store of an immediate) there, before it in every probe; it flips when
  more than about 33 statements follow the loop (a copy of ip.c with lines
  deleted: 4 of the SEND_NETWORK_B lines deleted keep it after, 5 move it
  before). Not found.
- The RW6/RW7 group (heartbeatMGR, proceedPDO, proceedSDO, Terminal,
  ObrCmd, udp_send, f_can_send, f_can_receive): each also differs in other
  ways (a kept `dlen + 8`, folded member displacements, a far pointer's
  RL2 where ours takes RL3: bootloader.c write, probe ag114_h h1-h3, RL2
  even with RL0 free, h1, h2). ag114_g/h: gold's temporary for a far store
  through a frame pointer is RL2.
- ag114_j j3, ag114_t: leaf loops with constant trips (gold's test at the
  top; j in RW5), agent 111's area. ag114_n n3: ours drops `ip.fr = 0`
  before `ip.fr = tos`, gold keeps the dead store.
- getReadResultNetworkDict and the `._FPARAM` misses: not reached.

### Agent 116: a hoisted product keeps its casts; a sunk constant set read after the enclosing block (2027-01-02, probes pa116 ag116_a, ag116_c, ag116_l, csh85, csh86)
- NOLHPREV (opt.rs cse_lhprev): WRONG CODE at -O 1 and -O 3, all four
  models (callgen c20370 f2, `vg = vc = r * 2; for (; k < 8; k++) tl[j] =
  r * 2;`). The rule matches the loop's `.lh = (long)(r * 2)` through its
  casts, keeps `r * 2` from the statement before the loop in `.lp`, and
  then replaced the whole right-hand side, casts and all, with the word
  `.lp`: the long was loaded with MOVW and stored with MOVL, its high word
  whatever A held (the `j * 4` offset), no EXTW/ZEXTW. Only X itself is
  replaced now, inside the casts, so `.lh = (long).lp` widens as gold does
  (gold: `MOVW A, RW4; EXTW; MOVL RL0, A`). No new flag: a correction.
- The code came in with 0d1c004 (2026-12-12) but could not be reached until
  b8f7db6 (NOLHXPURE, 2027-01-01) made widened pure products hoisted
  values; b8f7db6 is the first master commit with the wrong code (bisected
  on csh85).
- csh85: int to long (f2, negative and positive), unsigned to unsigned
  long (f3), an indexed store in the loop (f4); wrong on the old binary at
  -O 1/-O 3 in every model, right now.
- Callgen 123001-123400 (four models, six levels) all right; nothing
  related found.
- NOSINKAFT (codegen.rs pre_loop_sinks, NOPRESINK's): WRONG CODE at -O 3,
  all four models (longgen l23 f3 edited, `if (s < k) { n = k++; s = 2;
  while (..) { .. s += t; .. } } return s + ..;`). The sinking of a
  constant set past the loop's own setting asks whether the variable is
  read after the loop (NOPRESINKDEAD) only in the loop's own block: inside
  an if, with the only read after the if, it was taken as dead, so the set
  went past the loop's guard and was never made when the loop was not
  entered (the return read the old 0). Now the reads after each enclosing
  block count too; an enclosing loop counts when its test or step reads
  the variable, or its body does before a plain set of it at the body's
  top (mod kernel key_read's `mask = 1` at the outer body's top is still
  sunk, as gold does; counting the whole loop lost it at -O 3, -O 4 and
  -K SPEED); any read counts when the function has a goto. Gold sets `s = 2` before the guard (probe pa116
  ag116_l). The rule is from e4741f8 (2026-12-13); not bisected.
- csh86: that f3 (the loop entered and not), and a set inside an outer
  loop read after the inner loop (f4).
- Volgen 119009 (off by 512 at every level but -O 0) is original bug #12:
  gold's own -O 1 program prints the same wrong 725; both keep f1's
  `UC h` (h = a | 3, 255) in RW1 and step it with INCW, h * 2 giving 512.
Ext, mod, the corpus and the runtime library results are unchanged file for
file at every level; fallbacks unchanged.
## Agent 115: -K SIZE against -O 1: steps summed, `v = x++` into v, the inner counter first (2027-01-02, probes pa115 ag115_*)

Of the 21 ext functions exact at -O 1 but not at -K SIZE, the causes found:
`v = x++` and runs of constant steps at -O 4 and the two -K levels, and the
RW4/RW5 pair order of two nested counters. Every `level() == 1`,
`OPT_LEVEL == 1` and `< 2`/`< 3`/`< 4` gate (131 of them) was also widened
to -K SIZE on its own over every ext file: none gained, five lost (so none
is kept; the -K SIZE misses are not -O 1-only rules).
- NOSTEPSUM (opt.rs merge_steps, -O 4 and -K SIZE/SPEED): a word or long
  variable (pointer or integer, local or global, not a byte) stepped by
  constants in statements one after the other (`p++`, `p += k`, `p -= k`,
  the trailing step of `*p++ = v` or `v = *p++`) is stepped once at the
  last, by the sum, keeping the last statement's operator (`p += 5; p -= 3`
  is `SUBW #65534`); the others keep their lines only, and a sum of zero
  leaves neither (ag115_e, ag115_f, ag115_h; dhcpc.c dhcpc_send_message's
  `*buf_ptr++ = ..; buf_ptr += 10; buf_ptr += 192` as one `#203`).
  kmerge's pairs of `+=` are unchanged.
- NOSTEPINTO (assign1, -O 4 and -K SIZE/SPEED): `v = x++`, v a register
  word, x a word global, frame word or `@RWn` through a kept address:
  `MOVW RWv, x` / `INCW x`, not through RW4 (ag115_d d1, d5, d8, ag115_a;
  tcp.c tcp_getfreeport, udp.c udp_getfreeport). At -K SIZE the for's init
  step then also meets the loop's step as gold has it.
- NONEGKW (rmw_const_s): a signed word's constant below zero is printed
  signed from -1 down (`MOVW A, #-2`), not only below -15 (ag115_i n1-n3,
  every level).
- NOLKSMALL (NOLADDKA): a long in a register plus a constant a word load
  makes (-32768..65535) is `MOVN/MOV/MOVW/MOVX A, #k`, `ZEXTW`/`EXTW`,
  `ADDL A, RLn`; only a larger one is `ADDL A, #k` (ag115_j a1-a6, every
  level).
- NORVLSTEP1 (assign1): a long register local's `x += 1` / `x -= 1` is
  `INCL`/`DECL` in place (ag115_k h1-h4).
- NOP54STEPD (finalize_regs, beside NOP54DEEP): with both of the RW4/RW5
  pair stepped, the one stepped in the deeper loop goes first even when
  the other is read there too (ag115_l l1-l3; nmtMaster.c
  initCANopenMaster at -O 4 and both -K levels, whose `i << 5` is not
  hoisted there).
- NOTMPRL2VAR (codegen, NORL0TMP's move of an add's RL0 scratch): not
  to RL2 while a variable is held there (a long in RL2, or a word that
  finalize left in RW4 or RW5). The liveness scan after the add stops at
  a label, so a long local read again at the top of a loop was missed.
  Wrong code before, already on the base: longgen l122664 f2 at -O 1,
  SMALL and MEDIUM (`a` in RL2 overwritten by the hoisted
  `(gc & 0x7FFF) + (k & 0x7FFF)`'s left operand).
Ext (base 9a98a9e): -O 4 645 -> 649, -K SIZE 681 -> 685, -K SPEED
645 -> 649; -O 0 846, -O 1 701, -O 3 670 unchanged; none lost; mod
unchanged; runtime library exact files unchanged at O0, O1, O4, KSIZE.
Open (-K SIZE only, all allocator or CSE choices): init.c initCANopenMain
(gold keeps `80*i + 40*j` block-local in RW4, no hoist), sdo.c
writeNetworkDict (`&line` kept in the frame, not RW6), appLED.c LED_START
(the pointer scratch is RW5 at -O 1 but stays RW1 after finalize at
-K SIZE), tcp.c tcp_connect, tcp_send, tcp_poll (frame temporaries,
member loads kept), and the label drift after process_tcp_out; resetSDOline
was left to agent 112. Agent 111's ag111_e e1/e3 (gold builds the element
address in RW1 for `net_buf[8 + i++] = hw[2]`, ours `@RW1+sym`) and t3
(NOBLKRD) were looked at, not changed.

## Coordinator: NOSTEPINTO's kept-address case (wrong code)

Agent 115's NOSTEPINTO writes `v = x++` as `MOVW RWv, x` then `INCW x`. When x is read through a kept global address and the allocator gives v the same register (the address dies at this statement), `i = gi--` became `MOVW RW0, @RW0; DECW @RW0`: the step went through the new value. Wrong code: lg2 l169 f3 at -K SIZE, SMALL and MEDIUM (gate on 03587d0). The rule now skips a kept address held in v's own register, so the old copy through RW4 is used there. l169 is right in all four models at all six levels.
### Agent 117: RL0 for a far pointer's scratch, while entry across calls, sunk pointer constants (2027-01-02, probes pa117 ag117_*)
- NOLDLRL0 (finalize_regs, the segment split): a code scratch long is not
  given RL0 by a dead long local's pair (NOLSEGDEAD) nor as a register not
  live by flow (NOLUB0) while a local is still to be set in RW0/RW1: gold
  takes RL2 there (ag114_g g2, ag114_h h1, h2, ag117_c c1, c6). RL0 is
  still taken when RW0/RW1 are not used again, or the local's last read is
  in the same statement (a corpus function needed this). When that refusal
  leaves every setting in one register, the split is kept all the same
  (runtime library fwrite: RL2 in each statement, not RL3 over all).
- NOWPCALLOK (the NOWPREVN far path and its first-test check): a call
  between the setting and a `while` no longer stops the test being skipped
  when the variable is a plain local, its address never taken (ag117_d
  d4-d7, ag117_w; ext bootloader.c write at -O 1). Gold skips it for a
  global, a static or an address-taken local too, which is wrong code
  (docs/ORIGINAL-BUGS.md #17, not matched; ag117_e e1-e3).
- NOSINKUPTR (pre_loop_sinks, -O 3 and up): a pointer local set from an
  unsigned constant of its own size (`(T *)0x1000u`; the parser records
  these in UPTRK, since the folded constant loses the cast), read only as
  `*p++` in an always-entered `for`, not mentioned between or after the
  loop, is sunk to the loop past the statements between (those calls to
  `__` builtins only). ag117_k6, k7, k8; ext CopyLoaderToRam at -O 3, -O 4,
  -K SPEED.
- NOELSEKL (If codegen, -O 1 and up): `if (c) return; else S;` falling into
  an endless loop keeps the loop's line after the unused end label
  (ag117_g f4, ag112_q f6; ag117_x x1 is one line worse, a one-line
  function).
Ext: -O 1 703 -> 704, -O 3 672 -> 673, -O 4 652 -> 653, -K SPEED 652 ->
653; no LOST; mod and the corpus unchanged.
Open:
- `._FPARAM` misses: the register named is the next function's parameter
  stand-in; every such miss is followed by a function that is itself a
  large allocation miss. No separate rule.
- -O 3 if/else before an endless loop: gold numbers the else label one
  higher, gives it the next statement's line and drops an unbraced else
  arm's own line (ag117_f f3, f4, f7, ag117_g f3, f4, ag117_h f7, f8). No
  ext function found that this alone reaches.
- bootloader.c write: `(ulong)adr + 0x554` where gold reuses the masked
  value in RL2 (`MOVW A,#k; ZEXTW; ADDL A,RL2`); ours recomputes it. At -O
  1 ag117_c c1, c3 differ only in operand order.
- process_ip_out (NOPSLATE, about 33 statements after the loop): a copy
  with up to 40 calls after the loop (ag117_p) keeps the copy after the
  store in gold each time, so the count is not of statements.
- getReadResultNetworkDict: not reached.

### Agent 118: -O 1 ext survey; short-circuit rows, loop-test invariant loads, far stand-ins, kept loop flags, negation forms (2027-01-02, probes pa118)
Survey of the 77 ext misses at -O 1 on 03810d9 (first differing line
against gold and a one-line cause; the full list is pa118 survey_O1.txt):

| Group | n | Functions | Cause |
|---|---|---|---|
| Next function's header only | 7 | bootpc_run, https_findfile, fwait, CAN_ReceiveMessage, receiveMsgHandler, Send_Pkt, udp_close | the following function's `._FPARAM`/header; agent 117's area |
| RW6/RW7 pushed | 17 | f_can_receive, canRcvHardMB90591, f_can_send, heartbeatMGR, proceedPDO x2, Terminal, hex_convert x2, CAN_SendMessage, GetPak_Uart x2, ObrCmd, ObrCmd_R, process_udp_in, CreateAndSend_Pkt_UART0, DriverCanOpen | allocator; each also differs in other ways |
| Kept global address | 8 | parse_cmd x3 (bootloader, global, Terminal), OWSearch, DriverNDD, InitProgrammVar, CyclicModules, ReadAdc | ours keeps another global's address (`i_str`), gold keeps `#cmd_str` for the strcmp calls |
| Frame against register | 10 | buildPDO_CASH x2, SDOmGR x2, proceedSDO x2, readNetworkDict x2, proceedSYNC x2 | a named `pSize = &size` and the like in RW2 in gold, the frame in ours |
| Far long stand-in against named far pointer | 6 | erase, fwait, erase2, write2, write_MHX_com, write_MHX_com_R | gold's RL0 stand-in for a far parameter, the named pointer in the frame |
| Row CSE inside `||` | 2 | scanOD x2 | fixed (NOSCROWAV) |
| Interrupt handlers | 3 | CAN_0/1/2_IRQ | `MsgNbr` in a register in gold, frame in ours; RW6 against RW7 |
| DIO main | 1 | main | RW7 against RW0 for a kept `#LI_1` |
| Other, one each | 23 | arp_get_response (i and qstruct's registers swapped), pop3c_parselist (i in the frame), https_run (DTB: prefix), dhcpc/dns/smtp/tcp/udp/icmp line-level differences, PIN main (shared LUT), write (fixed, agent 117 NOWPCALLOK; the same rule as this entry's NOWPNCALL, which was dropped at the merge) | mixed |

Rules:
- NOSCROWAV (opt.rs cse_lrow): an if whose short-circuit test makes its
  longest far row once, with no use in either arm, now keeps the row
  (`.lc`) when it is available past the if. The true/false availability is
  worked out through `||`, `&&` and `!` (a || b: T = aT & (aF | bT), F =
  aF | bF; a && b the dual), and which arms fall through decides which set
  counts. Such a row goes in the frame (not RL0/RL2), the first made
  deepest. Gold probes ag118_t t1, t3, t5-t9, ag118_v, v2, v3. Ext
  objacces.c scanOD in both projects, all optimised levels.
- NOSHWVCMP (codegen.rs): the compare-reload marker (NOWVCMP) sees through
  the promotion of a word variable to its own size. Gold probe ag118_w w2,
  w7; scanOD.
- NOWHDEREF (opt.rs, -O 1 and -O 3 without -K SIZE): a while or do loop
  without calls, inner loops, labels or short circuits, whose body sets
  only plain locals: the largest invariant word or byte subexpressions of
  its test that read memory (derefs of non-volatile pointees, members
  through them, arithmetic on them) are loaded once before the loop into
  `.lh`. Gold probes ag118_h h1, h2, h5-h8, ag118_i; ext bootloader.c
  erase and fwait.
- NOFPSTDW (opt.rs allocator order): a named far pointer with the
  long-first weight and a heavier far pointer stand-in (PSTAND): by
  weight, the stand-in first. Only in a file whose functions refer to some
  static data that is not volatile (GPDEREF, set in codegen.rs generate()):
  in a file referring to none gold keeps the far loads in registers and
  makes no stand-in (ag118_e e1, not modelled; Flash2.c erase2). Gold
  probes ag118_e5 e1, ag118_e6 (a global pointer's read or store, an array
  element, a struct member, a scalar's store, an array passed: all switch
  it on; only I/O registers, parameters and pointers to locals do not).
- NOWPNCALL (codegen.rs while, NOWPREV2/NOWPREVN): a call between the
  loop flag's set and the loop no longer stops the flag's value being
  known when the flag is a plain local whose address is never taken (gold
  probe ag118_x x2, x5, x7; a global flag still stops, x6). Ext
  bootloader.c write (`flag` over `fwait(100)`).
  (Coordinator: dropped at the merge onto the branch. Agent 117's
  NOWPCALLOK is the same rule at the same two places, and is kept.)
- Negation (gold probes ag118_m, ag118_m2-m5; own whole program
  ag118_neg.c):
  - NOMULMNEG (opt.rs optimize, -O 1 up): a signed product with -1 is the
    negation; `(y * -1) * k` is `y * -k`. Not unsigned (`u * -1` stays
    MULUW).
  - NOSUBZNEG (codegen.rs ev): a signed word `0 - x` is made as `-x`
    (gold makes the two alike); at -O 1 up a promoted byte keeps the
    `0 - c` form.
  - NONEGWPTR (codegen.rs neg_word): `-*p`, `-p->m`, `-p[k]` through a near
    pointer variable: `MOVN A, #0; MOVW RWn, p; SUBW A, @RWn+d`; a leaf's
    pointer in RW4 only with a displacement, else RW0 (pushed).
  - NONEGBYTE1 (codegen.rs neg_word, -O 1 up): `-c` of a promoted byte,
    written cast or not, is gold's `0 - c` (`MOVN A, #0; MOV A, c; SUBW
    A`; through a byte pointer the swapped form with RW4). -O 0 keeps
    NEGW.
  - NOLNEGRW0 (codegen.rs, long negation through a pointer): a leaf's
    pointer in RW4 only with a displacement (i5: `-*p`, long, RW0).
- NOGULATER (codegen.rs rotated_loop's -O 3 guard): WRONG CODE at -O 3,
  SMALL and MEDIUM, already on 03810d9 (loopgen 125158 f1, `for (i = gi;
  (p->v || k > i) && (ga[k & 7] || i < (short)gu); i++)` after loops that
  keep gi's address in RW0 as `.g`). The init is `i = *.g, .lh = (k & 7)
  * 2`, and the allocator gave .lh RW0 once .g was dead past `i = *.g`;
  the guard, the test with the starting value substituted, then read
  `*.g` as `@RW0` after .lh's store (`CMPW A, @RW0` comparing with the
  index). When a later part of the init sets a register the starting value
  reads, the test now reads the variable as it is. Probe pa118 ag118_r1
  (f1 alone), right at every level in all four models.
Ext gains: -O 1 703 -> 708 (scanOD x2, erase, fwait, write), -O 3 672 ->
674, -O 4 652 -> 654, -K SIZE 681 -> 683, -K SPEED 652 -> 654 (scanOD x2);
-O 0 846/846. No losses at any level; mod unchanged (1632/1632 at -O 0,
1626/1632 elsewhere), no LOST lines.
Checks on the final binary: the runtime library match unchanged file for
file at -O 0, -O 1, -O 4 and -K SIZE (194, 136, 116, 130 of 196); corpus
r1001 1659/1659 in all four variants, r955 1734/1734, r967 1875/1875;
detext 10 deterministic; fallbacks over 200 generated programs (six levels,
four models) unchanged; whole programs (all four models, six levels) right
in csh, mg, mgd, cg, ag, ag2, fl, fl2, lg, 200 mixed generated programs
(125001-125200), 100 longgen (125601-125700), and 60 longgen
(61800-61859) at -O 0, -O 1, -O 3, -K SIZE (loopgen 125158 of the mixed
set was wrong at -O 3 SMALL/MEDIUM before NOGULATER, on the base too).
Open:
- Flash2.c erase2 and write2: in a file referring to no static data gold
  keeps the far parameter's loads in registers without a stand-in
  (ag118_e e1); not modelled.
- A leaf's RW4/RW5 order for a loop-test `.lh` against a counter: gold
  gives the counter RW4 and `.lh` RW5, ours the other way (also
  NOGMEMWH's k1); a bare `*p` hoisted: gold RW0/RW1 with a copy of p,
  ours RW4 (ag118_h h5, ag118_k k3, k4).
- parse_cmd x3: gold keeps `#cmd_str` (9 uses) in a register, ours
  `i_str`'s address (7 uses, given first at weight 3).
- Negation at -O 4 and -K SIZE: gold reassociates further (`s + r * -1`
  as `s - r`, `-r + r` as 0, `(r + 1) * -1` as `-1 - r`; ag118_m3 k4-k6,
  ag118_m5 i9, i16); at -O 0 `r * 0xFFFF` and `c * -1` load the
  constant as `MOVX A, #-1` and `*p * -1` multiplies `@RW0` (ag118_m2 n6,
  n9, ag118_m3 k8, k11, ag118_m4 j5, j6). Not done.
- ObrCmd (bootloader.c, global.c): past the negation, gold keeps `#LI_4`
  and `#LI_14` in RW0/RW1 across the function (NOT @RW0), ours uses the
  symbols; with the RW6/RW7 group.

## Agent 119: -O 4 and -K evaluation order of word sums, a block's row sum split (2027-01-02, probes pa119 ag119_*)

- NOO4RSUM (binop, -O 4 and both -K levels): a word sum whose operands
  are both sums or products (`a * 3 + b * 5`, `x * k + (y + 7)`) makes
  the right operand first (ag119_i i1, i2, i4, ag119_j j1, j2, ag119_m
  m1-m14, ag119_u u1-u8). Not a shift written `<<`, an xor or a
  difference (j3, j4, j6, j10).
- NOO4RCOST (beside it): inside an address the right goes first only for
  a pair of one kind. That means two byte indexes' products by non-powers
  of two, both in registers or both in memory (ag119_c c1, ag119_h h4),
  or both by 16 or more (h2). It also covers two word variables' products
  (ag119_n n7), and a row's two products with an offset index
  `(v * k + w * j) + (x + c)`, c not 1 (h1, c1). Any other address pair
  is made as written (n1-n3, n5, n6; sdo.c getSDOfreeLine, lifegrd.c
  getNodeState). An address sum is found three ways:
  - under a pointer sum being made;
  - by its text among the statement's address sums, either way round
    (the `@RWn+sym` path reassociates and meets them outside a pointer
    sum; mod af.c af_merge_heard);
  - by holding a kept temporary (af.c af_heard_add's `.cse * 32`).
- NOO4SPINE (o4_sum terms): only the left spine of a sum is flattened. A
  right operand that is itself a sum stays one term (ag119_j j1,
  ag119_i i4).
- NOCSBPSUM (cse_block): the block-local `(&g + t) + q` uses of a
  scaled-index temporary, q the same unchanged scaled local in each,
  take `t += q` at the set and `&g + t` at the uses (ag119_d d1, d4,
  ag119_c c1, init.c initCANopenMain).

Also cherry-picked the coordinator's NOSTEPINTO fix (b54f983).

Ext (base 03587d0): every level unchanged (-O 0 846, -O 1 703, -O 3 672,
-O 4 656, -K SIZE 685, -K SPEED 656); none lost; mod unchanged. init.c
initCANopenMain gets nearer: -K SIZE 78 -> 13 differing lines, -O 4 117
-> 50 (label drift only from earlier functions).

Open:
- -K SIZE initCANopenMain: gold keeps the k loop's entry `BRA` to its
  test, and ours skips it (DBGLOOP loop 16 skip=true). Cause not found;
  ag119_q q3 and q4 have the same missing entry jump.
- An address sum right under a pointer sum, the member at offset 0:
  gold makes `68*i + 34*j` as written, but once there is an offset it
  makes the right first (ag119_t t1, t3, t4, t6 against t2, t5, t7). Not
  done: the offset is often applied outside binop.
- Leads 2-6 from agent 115 (writeNetworkDict, LED_START, tcp.c, the
  tcp.c label drift) and agent 111's e1/e3/h2/h3/t3 were not reached.

### Agent 121: -O 1 ext survey groups; kept static objects, RL0 crowding, loop-first `.g`, chained loop tests, pre-step byte compares (2027-01-02, probes pa121 ag121_*)

Rules (each behind its own flag):
- NOACOBJ (cse_addrval): a static object that is not an array (a struct
  or a scalar) may have its address kept too, but only by the late
  placement, never as the first use (ag121_a-e; ext global.c
  CyclicModules).
- NORL0CROWD (long allocation): a long temporary is not given RL0 when
  two or more other values already hold RW0 and none holds RW1; it is
  then a frame temporary (CSET_FR), so the function is not remade
  without its temporaries (ag121_i, j, k, l, m, n; CyclicModules).
- NOGTWOHV (the loop-first rule for `.g`): at -O 1 a kept global
  address is not placed first when two named word locals meet it and
  each other and both are heavier than its loop weight (ag121 w1, w4,
  w5, t1-t3, p2 against u1-u5 and w2; dhcpc_send_message stays exact).
- NOLXCHAIN (loop_exit_jump): a loop test is not inverted when another
  conditional branch in the same block targets either of its labels
  (ag121_y y2-y4, y6, ag121_x x1, x2 against y1).
- NOCSESSYMA (NOCSESADDRD): "uses A" now means an operand that is A, AH,
  AL or @A..., not any letter A in the text (`#_STR_BOOTLOADER`)
  (ag121_pa q1, q2).
- NOBSTEPCMP (new `.bq` temporary, cse_bstep_cmp): a byte local's
  pre-step compared in a test with a byte that is not a constant
  (`if (++i < n)`, also `!=`, `&&`, signed, `--i`) is made in a
  temporary: the local is set from it, then the temporary is compared.
  Its register is RW0 or RW1 only when nothing else holds that
  register, otherwise RW4 or RW5. A word local, or a constant on the
  other side, does not do this (ag121_z z1, z3, z7, z8, ag121_zb b1,
  b3-b6, b8, b9 against b2, z2; parse_cmd x3). `.bq` is in the
  NOINNERDEF list and is not live into its node.

Results: ext -O 1 708 -> 712 (CyclicModules,
bootloader.c, global.c parse_cmd, Terminal.c parse_cmd_t); every other
level, mod and corpus unchanged; none lost; the runtime library
byte-identical at -O 0, -O 1, -O 4, -K SIZE; fallbacks at -O 1 154 -> 148.

Open:
- RW6/RW7 group (e.g. canOpenDriver.c canRcvHardMB90591, variahw.c
  hex_convert): gold keeps a reread member load in RW5 rather than a
  kept address in RW6; not reached.
- Frame against register: readNetworkDict's pSize (ours frame, w=5
  after two `.cse`s lose their registers), pop3c_run (gold keeps a long
  in the frame, ours RL0). Not reached.
- Probes still missing: ag121_e e3/e4/e7, k2, k3, l2, m3-m6, n1-n5 (gold's
  weights seem to count occurrences), w3, zb b5, b7.
## Agent 120: -O 4 row sums right first, the row's common value off the loop counter, RW1 swapped (2027-01-02, probes pa120 ag120_*)
- NOJNCSE (allocate_w0): a named word local (not a parameter nor a
  stand-in) read at a join and indexing, or (NOJNLOOP) live round a loop
  where the common value's sum is made again, interferes with an indexing
  `.cse` whose last mention is before the local's first. ag112_sl g1-g4,
  ag112_sm h3-h6 (-O 1), ext sdo.c resetSDOline (-O 4). Not a `.cse` made
  after a loop of the local (mod sq_check_data), nor a flag set before
  branches (mod af_check_start).
- NORETLNO3 (rotated loop end): at -O 3 and up too, a body ending in a
  bare `if (c) return;` keeps the test and the jump back on the return's
  line (ag120_f v1-v4, v6, v8-va; ag112_r f2, f3, f7; not a value returned,
  v5, nor an arm doing more, ag112_r f1). No ext change.
- NOLQO4 (NOCONDTMPP): not at -O 4 nor -K SPEED, where gold makes the
  value first and the pointer after it (ag120_k m1-m3, m6, m7; ag120_j j1,
  j3). Ext util.c ctobits at -O 4 and -K SPEED.
- NOLINRF (binop_rest, -O 4, -K SIZE, -K SPEED): a word row sum of two
  subscripts with a further index or constant added, and that row sum
  itself, are made right first (ag120_b p1, p2, p4-p6); NOUWRSUM: so too a
  sum of linear terms reading an unsigned word (ag120_l s2, s5-s9, ag120_d
  r9, ag120_c qc). A plain two-subscript row sum stays left first (p3, r1,
  r3, sa3), as does one already made with the smaller stride on the left
  (mod af_heard_add).
- NOW1DEAD (finalize_regs segments): a word temporary's setting may take
  RW1 where RW1's local (common values only, not a `.lv`: ext appLED.c
  LED_POS_1) is dead by span and by flow, when a later word temporary
  sits in RW1 inside that setting and RW4 or RW5 is free for it; that one
  then moves on, and the first one's later settings take RW1 too (ag120_m
  w1, resetSDOline). Without the flow check a longgen function (l127657
  f2, -O 1) set RW1 over its live local; the clash check caught it and
  the function fell back, so it was never wrong code in the output.
Ext: -O 4 657 -> 660, -K SPEED 657 -> 660 (resetSDOline in both sdo.c
files, ctobits); others unchanged; mod and the corpus unchanged.
Open:
- Explicit int sums of linear terms (`ga[b*20+n*5]`) are right first in
  gold at -O 4 and -K SIZE (ag120_c q1-q3, q5, q6, q8, q9, qa, qb), but
  left first with a shift or bitwise operand (q7, qd, r7, rb); taking them
  lost ext and mod functions, not done.
- The -O 3 if-return-else before `while (1)` (ag117_f, g, h): no ext
  function reaches it alone.
- bootloader.c write at -O 3: keeping the `.ar` long in RL2 there as at -O
  1 matches its masked value (ag120_e e1), but the rest of write still
  differs (the seq pointers kept in the frame, `*adr` kept in the loop) and
  it raised the fallbacks in longgen programs at -O 3 and up; not kept.
- sendSDOabort at -O 4: the next function SDOmGR's parameters stay in
  registers in gold.
## Agent 122: loop entry after an aggregate row, offset-0 address sums, a moved `.lv` and dlow (2027-01-02, probes pa122 ag122_*)

Rules:
- NOAGGROWBRA (-O 1 and -K SIZE, the loop-entry scan): a statement that
  reads or sets inside an aggregate element picked by a variable index
  (`gb[i][j]`, `gs[i].m`, `gs[i][0].m`, `ga[i][0][j]`, `q[i][j]`,
  `ps[i].m`) is noted by its line at parse time, before opt reassociates
  the address into `gc[i*4+j]`. A loop after such a statement in the same
  block is entered with a `BRA` to its test, not past it (ag122_q q3, q4,
  ag122_a-d; init.c initCANopenMain's k loop). Not for `gc[i*4+j]`,
  `gb[i][2]`, `gb[1][i]`, `gst.arr[i]` or `pst->arr[i]`. At -O 1 it does
  not apply when the row index is a hoisted `.lh`. The lines are kept in
  a set rather than as markers in the output, because markers upset
  other peepholes (mod misc tmo_add, audio_set_tone, lcd_send_seg_a,
  vol_calc).
- NOADRDISP0 (-O 4 and -K, beside NOO4RSUM): for two variables'
  products by constants, the whole index of an access with no
  displacement and nothing else added is made row first (the larger
  stride). Displaced by a member or a constant, or with another index
  added, the column goes first. Two word variables' products still go
  right first (ag122_t t1-t11, ag122_u, ag122_v, ag122_w; this settles
  agent 119's t1/t3/t4/t6 against t2/t5/t7). The accesses are noted per
  statement by their sorted index terms. An element under `&s[i].f`
  does not count on its own (mod af.c af_heard_add, af_merge_heard).
- NOIPVRFIRST (NOIPOWN1's splice): the stepped local is read first and
  the other term added, but only when that term is made in this
  statement (ag122_k k1; init.c initCANopenMain at -K SIZE). At -O 1 the
  other term is often a kept `.lh` in RW6, and that case stays as
  before.
- NODLOWVMAP (finalize_regs, NODLOWNAMED's test): the named registers
  are looked up through finalize's own moves (vmap). LED_START's `.lv`
  was moved from RW4 to RW1, but NAMED_REGS still said RW4. So dlow(1)
  gave RW1 to the pointer scratch where gold uses RW5 (appLED.c
  LED_START at -K SIZE, -O 4, -K SPEED).

Ext (base 9f56112): -K SIZE 687 -> 690 (both initCANopenMain, LED_START),
-O 4 659 -> 660 and -K SPEED 659 -> 660 (LED_START). -O 0, -O 1 and -O 3
are unchanged. Nothing was lost, and mod is unchanged.

Open:
- tcp.c tcp_connect at -K SIZE, -O 4 and -K SPEED: gold makes no
  pointer copy for `soc->send_unacked = tcp_initseq()` (neither `.pcs`
  nor NOCALLPCP's copy). It keeps the long it just stored in RL2 for the
  next statement's read of the same member (ag122_m m1, m2, m4, m5,
  ag122_n n6, n8). Not in RL2 when the next statement pushes arguments
  (pul.c main). With a global source gold reads the global again
  (ag122_m m3). Both were tried, and they make tcp_connect's body exact.
  But process_tcp_in then loses its `len` register, which shows up in
  tcp_init's trailing header: the `.mo`/`.cv` retry order changes. So
  they were left out. tcp_send and tcp_poll need loads of members kept
  across statements, and a frame temporary.
- Flash2.c erase2 and write2: in ag118_e e1 gold keeps `*sa` and
  `*sa & 128` in registers (RW2, RW0) across the loop's if statements,
  and puts seq_AAAA in the frame. That is load CSE across statements in
  a file with no static data, and it was not attempted.
- Remaining loop-entry differences: a5, a8 and b20 (a global read as an
  index). Remaining address-order differences: z2, z3 and z5 (symbol
  placement, three terms), and the displacement's placement in loops
  (y1-y8, x probes against fold_disp).
- ag122_l l2 at -O 1 shows the same RW1-against-RW5 choice with `t` a
  named local. Not examined.

## Agent 122 (follow-up): agent 120's NOLINRF and NOW1DEAD made to agree with 122's gains (2027-01-02)

On top of bef8c66, agent 120's batch undid agent 122's five gains. Two
rules fix that:
- NOW1VMAP (finalize_regs, NOW1DEAD's test): whether RW1 holds a named
  value is looked up through finalize's own moves (vmap), as NODLOWVMAP
  does for dlow. LED_START's `.lv` is moved from RW4 to RW1, and
  NAMED_REGS still said RW4, so NOW1DEAD gave the pointer scratch RW1
  (appLED.c LED_START at -K SIZE, -O 4 and -K SPEED). This also fixes
  ag122_l l2 and l3 at -O 1.
- NOLINSTEP1 (both NOLINRF sites): `v + 1`, with v an unsigned byte local
  held in a register, is not made right first. It is left to
  step_plus1, which puts the row first and steps v into the sum
  (init.c initCANopenMain's `readNetworkDictWaited[i][j].data[k]` at -K
  SIZE, where the member offset 1 makes `k + 1`). Agent 120's ag120_b p6
  adds 1 to a parameter, and that case stays right first.

Agent 120's probes (ag120_b, ag120_c, ag120_cq, ag120_d, ag120_l,
ag120_m) give the same results with and without the two rules.

### Agent 124: -O 1 loop-body locals in RW4/RW5, a frame array's element address in place, kept long loop tests (2027-01-02, probes pa124 ag124_*)

Rules (each behind its own flag):
- NOLLBODY (allocate_w0 base registers): at -O 1 in a leaf function, a
  named word or byte local (or a post-step's old value `~pi`) that is set
  once and read only within one pass of a loop's body, never live round
  the loop nor out of it, and not a switch's value, takes RW4 then RW5,
  even with a pointer or a long about; one live over a shift through R0
  (a variable count, or a long) takes RW5 first (ag124_r r1-r5, ag124_h1,
  ag124_h2 h1-h4, ag124_la la1-la3). Set again on a branch it stays low
  (Terminal.c hextoB, global.c StrHexToLong_R); a switch's value too
  (mod text_check).
- NOLBLONG: such a local is not pushed off RW4/RW5 by a long in RL0
  (NOLONG012) (ag124_la la1, la2).
- NOLLIXG: such a `~pi` indexing a global array has the symbol added in
  its register, `MOVW A, #_out; ADDW RW5, A`, as NOIXGADDR (ag124_la).
- NOOLDTIE (the comparator): at -O 1 in a leaf, a `~pi` tied with a
  named local goes after it (ag124_r r5).
- NOSTRET (st_only): `return p` does not stop a pointer counting as
  only stored through (ag124_p p1, p4-p6, ag124_w a1-a3).
- NOSTEPADDIN (assign_in): at -O 1, `num[pos++] = v` with `num` a frame
  array: `MOVEA A, @RW3+d; ADDW RWn, A; ... MOV @RWn, A`, the old value's
  own register made the address (ag124_r, ag124_h1).
- NOBUSYSEG (finalize_regs): a VW4/VW5 shared by locals each set and
  read in straight code is busy only when the statements one of them
  lives through use the code's own registers, not when the code between
  them does (hex_convert: `c`, then the shift's R0, then the old value).
- NOIMMSTA (a_dead_past): `MOV @RWn, #k` leaves A alone (ag124_s).
- NOKALONG (loop tests): a long tested by `MOVL A, x; BNE` (register,
  frame or global) is still in A at the body's first use of it, as
  NOKEEPABR does for words (ag124_lt t2, t4-t6, t9).
- NOIXXCAST, NOSYMXCAST: an unsigned byte register local widened by an
  explicit cast as an index, `tab[(unsigned)c]` and
  `"0123..."[(unsigned)c]`, is used as the implicit widening is
  (`@RWn+_tab`; `MOVW A, #LS_0; ADDW A, RW4`) (ag124_ix x2, ag124_ls l3).
- NOLHTESTK (NOLHHI): a hoisted `.lh` only compared with a constant (a
  loop's test) does not push the local it lies in to RW5; the local
  takes RW4 (ag124_m m1, m3, m5; agent 118's ag118_k k1).

Results: ext -O 1 712 -> 714 (variahw.c hex_convert, both copies);
other levels, mod and the corpus unchanged; none lost; the runtime
library the same file for file at -O 0, -O 1, -O 4, -K SIZE.
Fallbacks (300 generated programs, MEDIUM) unchanged at every level
(HOLD/PLAIN -O 0 112, -O 1 137, -O 3 133, -O 4 134, -K SIZE 147,
-K SPEED 152). Whole programs (all four models, six levels) right in
csh, mg, mgd, cg, ag, ag2, fl, fl2, lg, lg2, 100 longgen (131601-131700)
and the 60 longgen (62400-62459, four levels); 200 mixed generated
programs (131001-131200) right but g131069 (volgen) at -O 4, -K SIZE and
-K SPEED, the same code as the base (original bug #12's class). detext
10 deterministic.

A global weight change (no x3 pointer multiplier, with or without a
parameter's load penalty) was tried and loses 5-14 ext -O 1 functions:
too many rules are fitted to the present weights.

Open:
- A bare `*p` hoisted (ag118_k k3, k4): gold copies p into a register
  and keeps the value low (RW0/RW1); ours RW4. Not done.
- `c = v & 15` from a long: gold has `ZEXTW; ZEXT` for a byte `c`
  (ag124_lt t6, t8; ours no ZEXT) and no ZEXTW when it is an `int c`
  declaration's initialiser (ag124_la la1). Not done.
- Indexing a string literal by a register local (ag124_ls l1, l2, l4):
  gold gives the local RW4 and adds the symbol; ours puts it in RW0 for
  `@RW0+LS_n`. Not done.
- ObrCmd, readNetworkDict, pop3c_run and canRcvHardMB90591 (volatile
  bit-field read order, and the address form) were not reached.
