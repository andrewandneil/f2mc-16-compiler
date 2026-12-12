#!/usr/bin/env python3
"""Compare our compiler's .asm with the original's for the corpus.

    tools/compare.py            summary for every file
    tools/compare.py foo        show the first differing function of foo.c
    tools/compare.py -a foo    show every differing function
    tools/compare.py -x ...     exact comparison (no label renumbering)

Normalised comparison renumbers L_ labels by first appearance and masks
the temporary .i name, so it measures identical machine code.
"""
import os, re, subprocess, sys, difflib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GOLD = os.path.join(ROOT, "golden", "work")
OUT = os.path.join(ROOT, "target", "cmp")
# VAR=NAME: compare against golden/var/NAME (built by tools/variants.sh)
VAR = os.environ.get("VAR")
GOLD_ASM = os.path.join(ROOT, "golden", "var", VAR) if VAR else GOLD
VFLAGS = open(os.path.join(GOLD_ASM, "FLAGS")).read().split() if VAR else None
if VAR:
    OUT = os.path.join(OUT, VAR)
BIN = os.path.join(ROOT, "target", "release", "fcc907")
SYSDIR = os.path.expanduser(os.environ.get("SOFTUNE", "~/opt/softune907") + "/v30l10/lib/907/include")
# (the include directory as the original, under Wine, names it)
SYSDISP = "Z:" + SYSDIR.replace("/", "\\")

def compile_ours(c):
    b = c[:-2]
    os.makedirs(OUT, exist_ok=True)
    gold = open(os.path.join(GOLD_ASM, b + ".asm"), encoding="latin1").read()
    m = re.search(r'\._FILE\t"(C:\\[^"]*\.i)"', gold)
    env = dict(os.environ, INC907=SYSDIR)
    flags = VFLAGS if VFLAGS is not None else ["-cpu", "MB90F549G", "-model", "MEDIUM", "-g"]
    args = [BIN, *flags, "-s", "CONST=NCONST_" + b,
            "-I", "include", "-S", c, "-o", os.path.join(OUT, b + ".asm"),
            "-sys-include-display", SYSDISP]
    if m:
        args += ["-temp-i", m.group(1)]
    # (a crash must not leave an earlier run's output behind for other tools)
    out = os.path.join(OUT, b + ".asm")
    if os.path.exists(out):
        os.remove(out)
    r = subprocess.run(args, cwd=GOLD, env=env, capture_output=True, text=True)
    path = os.path.join(OUT, b + ".asm")
    if r.returncode != 0 or not os.path.exists(path):
        return None, r.stderr
    return open(path, encoding="latin1").read(), r.stderr

def norm(text, exact):
    text = text.replace("\r\n", "\n")
    text = re.sub(r'(\._FILE\t")C:\\[^"]*\.i"', r'\1TEMP.i"', text)
    if exact:
        return text.split("\n")
    out, lab = [], {}
    def sub(m):
        k = m.group(0)
        if k not in lab:
            lab[k] = "L_%d" % len(lab)
        return lab[k]
    for l in text.split("\n"):
        if l == ";-------begin_of_function":
            lab = {}
        out.append(re.sub(r"\bL_\d+\b", sub, l))
    return out

def functions(lines):
    """Split into chunks: header, then one per function (by begin_of_function)."""
    chunks, cur, name = [], [], "<head>"
    for l in lines:
        if l.startswith("\t._SYMBOL") and ", F, " in l and chunks is not None and cur and \
                not any(x.startswith(";-------begin") for x in cur[-1:]):
            pass
        if l == ";-------begin_of_function":
            chunks.append((name, cur))
            cur, name = [], "?"
        if name == "?" and re.match(r"^_\w+:$", l):
            name = l[:-1]
        cur.append(l)
    chunks.append((name, cur))
    return chunks

def main():
    args = sys.argv[1:]
    exact = "-x" in args
    show_all = "-a" in args
    args = [a for a in args if not a.startswith("-")]
    subprocess.run(["cargo", "build", "--release", "-q"], cwd=ROOT, check=True)
    files = sorted(f for f in os.listdir(GOLD) if f.endswith(".c"))
    if args:
        files = [a + ".c" for a in args]
    tot_f = ok_f = tot_fn = ok_fn = 0
    for c in files:
        gold = norm(open(os.path.join(GOLD_ASM, c[:-2] + ".asm"), encoding="latin1").read(), exact)
        mine, err = compile_ours(c)
        tot_f += 1
        if mine is None:
            print("%-10s FAILED: %s" % (c, err.strip().splitlines()[:3]))
            continue
        mine = norm(mine, exact)
        gf, mf = functions(gold), functions(mine)
        gd = dict(gf)
        n_ok = sum(1 for n, b in mf if n in gd and gd[n] == b and n != "<head>")
        n_tot = len(gf) - 1
        tot_fn += n_tot
        ok_fn += n_ok
        same = gold == mine
        ok_f += same
        if not args:
            print("%-10s %s  functions %4d/%-4d" % (c[:-2], "OK  " if same else "diff", n_ok, n_tot))
            continue
        print("%s: %s, functions %d/%d" % (c, "identical" if same else "differs", n_ok, n_tot))
        md = dict(mf)
        shown = 0
        for n, b in gf:
            mb = md.get(n)
            if mb == b:
                continue
            print("=== %s" % n)
            for d in difflib.unified_diff(b, mb or [], "orig", "ours", lineterm="", n=3):
                print(d)
            shown += 1
            if not show_all and shown >= 1:
                break
    if not args:
        print("files identical %d/%d, functions identical %d/%d" % (ok_f, tot_f, ok_fn, tot_fn))

main()
