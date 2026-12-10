import re, subprocess, sys, os
# score.py src.c orig.asm : per function, ours vs original
src, orig = sys.argv[1], sys.argv[2]
lines = open(src).read().splitlines()
hdr = [l for l in lines if not re.match(r'^(int|long|void|unsigned) \w+\(.*\{', l)]
fns = [l for l in lines if re.match(r'^(int|long|void|unsigned) \w+\(.*\{', l)]
def funcs(t):
    t = t.replace('\r', '')
    d = {}
    for m in re.finditer(r'^_(\w+):\n(\tLINK.*?)RETP', t, re.S | re.M):
        body = re.sub(r'(?m)^\t\._.*\n', '', m.group(2)); seen = {}
        body = re.sub(r'\bL_\d+\b', lambda x: seen.setdefault(x.group(0), 'L%d' % len(seen)), body)
        d[m.group(1)] = body
    return d
o = funcs(open(orig, encoding='latin1').read())
res = {'match': [], 'refused': [], 'differ': []}
env = dict(os.environ, INC907=os.path.expanduser('~/opt/softune907/v30l10/lib/907/include'))
for f in fns:
    name = re.match(r'^\w+ (\w+)\(', f).group(1)
    open('one.c', 'w').write('\n'.join(hdr + [f]) + '\n')
    r = subprocess.run([os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'target', 'release', 'fcc907'), '-cpu', 'MB90F549G', '-model', 'MEDIUM', *os.environ.get('FCCFLAGS', '').split(), '-S', 'one.c', '-o', 'one.asm'], env=env, capture_output=True, text=True)
    if r.returncode != 0:
        res['refused'].append(name); continue
    u = funcs(open('one.asm', encoding='latin1').read())
    res['match' if u.get(name) == o.get(name) else 'differ'].append(name)
print('match %d, refused %d, differ %d' % tuple(len(res[k]) for k in ('match', 'refused', 'differ')))
if len(sys.argv) > 3:
    print('refused:', ' '.join(res['refused'])); print('differ:', ' '.join(res['differ']))
