#!/usr/bin/env python3
"""Compare many C statements against the original compiler in ONE Wine run.

    tools/pbatch.py 'DECLS' < statements.txt      (one statement per line)

Each statement becomes the body of its own function f1..fN in a single file;
the original compiles the file once (under Wine, through tools/softune.sh),
ours compiles it too, and the bodies are compared function by function.
The original's output is cached by the file's text, so a re-run after a
fix starts no Wine at all.  Set PB_SIG to change the parameter list.
"""
import hashlib, os, re, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CACHE = os.environ.get("PB_CACHE", "/tmp/claude-1000/s/073742451766/scratchpad/pbcache")
INC = os.path.expanduser("~/opt/softune907/v30l10/lib/907/include")
SIG = os.environ.get("PB_SIG", "int q, unsigned char *p")
ARGS = os.environ.get("PB_ARGS", "-cpu MB90F549G -model MEDIUM -g").split()


def bodies(asm):
    out, cur, name = {}, None, None
    for l in asm.replace("\r", "").split("\n"):
        m = re.match(r"^(_f\d+):", l)
        if m:
            name, cur = m.group(1), []
            continue
        if cur is None:
            continue
        s = l.strip()
        if s.startswith("._") or s.startswith(";") or not s:
            continue
        if s.startswith("LINK") or s.startswith("UNLINK"):
            continue
        if s.startswith("RETP") or s.startswith("RET"):
            out[name] = " ".join(" ".join(x.split()) for x in cur)
            cur = None
            continue
        cur.append(s)
    return out


def original(src):
    os.makedirs(CACHE, exist_ok=True)
    key = os.path.join(CACHE, hashlib.sha256(src.encode()).hexdigest() + ".asm")
    if os.path.exists(key):
        return open(key, encoding="latin1").read()
    d = tempfile.mkdtemp(dir=os.path.dirname(CACHE))
    open(os.path.join(d, "p.c"), "w").write(src)
    # output to a file, not a pipe: a wineserver started here inherits the
    # descriptors and would keep a pipe open
    log = os.path.join(d, "log.txt")
    with open(log, "w") as lf:
        subprocess.run([os.path.join(ROOT, "tools", "softune.sh"), "fcc907s.exe", *ARGS, "-S", "p.c"],
                       cwd=d, stdin=subprocess.DEVNULL, stdout=lf, stderr=subprocess.STDOUT)
    # stop this prefix's wineserver (only the Softune prefix)
    env = dict(os.environ, WINEPREFIX=os.path.expanduser("~/opt/softune907/prefix"))
    subprocess.run(["wineserver", "-k"], env=env, stdin=subprocess.DEVNULL,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    p = os.path.join(d, "p.asm")
    if not os.path.exists(p):
        sys.exit("original failed:\n" + open(log, errors="replace").read())
    asm = open(p, encoding="latin1").read()
    open(key, "w", encoding="latin1").write(asm)
    return asm


def ours(src):
    d = tempfile.mkdtemp(dir=os.path.dirname(CACHE))
    c, a = os.path.join(d, "p.c"), os.path.join(d, "p.asm")
    open(c, "w").write(src)
    env = dict(os.environ, INC907=INC)
    r = subprocess.run([os.path.join(ROOT, "target", "release", "fcc907"), *ARGS, "-S", c, "-o", a],
                       env=env, capture_output=True, text=True)
    return open(a, encoding="latin1").read() if os.path.exists(a) else ""


def main():
    decls = sys.argv[1] if len(sys.argv) > 1 else ""
    stmts = [l.rstrip("\n") for l in sys.stdin if l.strip()]
    src = decls + "\n" + "".join(f"void f{i + 1}({SIG}){{ {s} }}\n" for i, s in enumerate(stmts))
    o, u = bodies(original(src)), bodies(ours(src))
    bad = 0
    for i, s in enumerate(stmts):
        n = f"_f{i + 1}"
        if o.get(n) == u.get(n):
            print("ok", s)
        else:
            bad += 1
            print("==", s)
            print("  o:", o.get(n))
            print("  u:", u.get(n))
    print(f"{len(stmts) - bad}/{len(stmts)} match")


main()
