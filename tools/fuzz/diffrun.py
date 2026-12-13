"""Differential run: each function of a fuzz file, as compiled by the
original and by ours, executed on the same random states.

diffrun.py src.c orig.asm [ours.asm] [func...]
(ours compiled per function if not given; FUZZOPT="-O 3" sets its flags)
"""
import os, random, re, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from emu import Machine, EmuError, parse

src, orig = sys.argv[1], sys.argv[2]
lines = open(src).read().splitlines()
pat = r'^(int|long|void|unsigned) \w+\(.*\{'
hdr = [l for l in lines if not re.match(pat, l)]
fns = [(re.match(r'^(\w+) (\w+)\(', l).group(2), re.match(r'^(\w+)', l).group(1), l) for l in lines if re.match(pat, l)]
env = dict(os.environ, INC907=os.path.expanduser('~/opt/softune907/v30l10/lib/907/include'))
BIN = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'target', 'release', 'fcc907')

STUBS = {
    'fw': (lambda a: ((a(0) * 3 + 1) & 0xFFFF, 2)),
    'fw2': (lambda a: ((a(0) * 5 - a(1)) & 0xFFFF, 2)),
    'fl': (lambda a: (((a(0) << 16) | (a(0) * 7 & 0xFFFF)) & 0xFFFFFFFF, 4)),
}

GLOBALS = ['gi', 'gu', 'gc', 'guc', 'gl', 'gul', 'ai', 'ac', 'al', 's', 'sp', 'sa', 'ip', 'lp', 'fp', 'ab', 'aw', 'vc', 'n8', 'st']
SIZES = {'gi': 2, 'gu': 2, 'gc': 1, 'guc': 1, 'gl': 4, 'gul': 4, 'ai': 8, 'ac': 4, 'al': 8, 's': 8, 'sp': 2, 'sa': 16, 'ip': 2, 'lp': 2, 'fp': 4,
         'ab': 16, 'aw': 32, 'vc': 1, 'n8': 1, 'st': 4}


def layout():
    syms, a = {}, 0x0100
    for g in GLOBALS:
        syms['_' + g] = a
        a += SIZES[g] + (SIZES[g] & 1)
    return syms


def init_state(rng):
    mem = bytearray(0x10000)
    syms = layout()
    for g in GLOBALS:
        for k in range(SIZES[g]):
            mem[syms['_' + g] + k] = rng.randrange(256)
    # pointers to a heap
    heap = {'sp': 0x2000, 'ip': 0x2020, 'lp': 0x2040}
    for p, a in heap.items():
        mem[syms['_' + p]] = a & 0xFF
        mem[syms['_' + p] + 1] = a >> 8
    for k in range(0x80):
        mem[0x2000 + k] = rng.randrange(256)
    return mem, syms


def run(asm_funcs, labels, name, mem, syms, param):
    m = Machine(asm_funcs, labels, syms, bytearray(mem), STUBS)
    m.watch = {syms['_vc']} if '_vc' in syms else set()
    m.push(param)          # the argument
    # garbage in the registers the caller does not rely on
    m.rw = [0x1111, 0x2222, 0, 0, 0x5555, 0x6666, 0x7777, 0x8888]
    m.A = 0x99998888
    # the call: return address
    m.push(0)
    m.push(0)
    m.run(name)
    return m


def compare(name, rtype, of, ol, uf, ul, rng):
    for trial in range(6):
        mem, syms = init_state(rng)
        param = rng.randrange(0x10000) if trial else rng.randrange(8)
        res = []
        for f, l in ((of, ol), (uf, ul)):
            try:
                m = run(f, l, name, mem, syms, param)
                ret = {'int': m.AL, 'long': m.A, 'unsigned': m.AL}.get(rtype)
                res.append(('ok', ret, bytes(m.mem[0x100:0x200]) + bytes(m.mem[0x2000:0x2080]), m.rw[0:3] + m.rw[6:8], m.wreads))
            except EmuError as e:
                res.append(('err', str(e)))
            except KeyError as e:
                res.append(('err', 'key ' + str(e)))
        (o, u) = res
        if o[0] == 'err' and u[0] == 'err' and 'div0' in o[1]:
            continue
        if o[0] == 'err':
            return 'orig-error: ' + o[1]
        if u[0] == 'err':
            return 'ours-error: ' + u[1]
        if o[1] != u[1]:
            return 'return differs (orig %s, ours %s) param %d' % (hex(o[1]), hex(u[1]), param)
        if o[2] != u[2]:
            diffs = [i for i in range(len(o[2])) if o[2][i] != u[2][i]]
            return 'memory differs at %s' % [hex(0x100 + i if i < 0x100 else 0x2000 + i - 0x100) for i in diffs[:4]]
        if o[3] != u[3]:
            return 'callee-saved register differs'
        if o[4] != u[4]:
            return 'volatile reads differ (orig %d, ours %d) param %d' % (o[4], u[4], param)
    return None


ofuncs, olabels, _ = parse(open(orig, encoding='latin1').read())
rng = random.Random(7)
bad = good = 0
rest = sys.argv[3:]
ours = rest.pop(0) if rest and rest[0].endswith('.asm') else None
only = rest or None
if ours:
    ufuncs, ulabels, _ = parse(open(ours, encoding='latin1').read())
for name, rtype, line in fns:
    if only and name not in only:
        continue
    if not ours:
        open('one.c', 'w').write('\n'.join(hdr + [line]) + '\n')
        r = subprocess.run([BIN, '-cpu', 'MB90F549G', '-model', 'MEDIUM'] + os.environ.get('FUZZOPT', '').split() + ['-S', 'one.c', '-o', 'one.asm'], env=env, capture_output=True, text=True)
        if r.returncode != 0:
            continue
        ufuncs, ulabels, _ = parse(open('one.asm', encoding='latin1').read())
    if '_' + name not in ofuncs or '_' + name not in ufuncs:
        print(name, 'missing')
        continue
    verdict = compare('_' + name, rtype, ofuncs, olabels, ufuncs, ulabels, rng)
    if verdict:
        bad += 1
        print('%s: %s\n    %s' % (name, verdict, line))
    else:
        good += 1
print('agree %d, disagree %d' % (good, bad))
