import re, subprocess, sys, os, difflib
# show.py src.c orig.asm name... : the C line and a diff for each
src, orig = sys.argv[1], sys.argv[2]
lines = open(src).read().splitlines()
pat = r'^(int|long|void|unsigned) \w+\(.*\{'
hdr = [l for l in lines if not re.match(pat, l)]
fns = {re.match(r'^\w+ (\w+)\(', l).group(1): l for l in lines if re.match(pat, l)}
def funcs(t):
    t = t.replace('\r', '')
    return {m.group(1): re.sub(r'(?m)^\t\._.*\n', '', m.group(2)) for m in re.finditer(r'^_(\w+):\n(\tLINK.*?)RETP', t, re.S | re.M)}
o = funcs(open(orig, encoding='latin1').read())
env = dict(os.environ, INC907=os.path.expanduser('~/opt/softune907/v30l10/lib/907/include'))
names = sys.argv[3:]
if names == ['smallest']:
    names = sorted(fns, key=lambda n: len(fns[n]))
for name in names:
    open('one.c', 'w').write('\n'.join(hdr + [fns[name]]) + '\n')
    subprocess.run([os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'target', 'release', 'fcc907'), '-cpu', 'MB90F549G', '-model', 'MEDIUM', *os.environ.get('FCCFLAGS', '').split(), '-S', 'one.c', '-o', 'one.asm'], env=env, capture_output=True)
    u = funcs(open('one.asm', encoding='latin1').read())
    norm = lambda b: re.sub(r'\bL_\d+\b', 'L', b or '')
    if norm(u.get(name)) == norm(o.get(name)):
        continue
    print('=====', fns[name])
    for l in difflib.unified_diff(norm(o.get(name)).splitlines(), norm(u.get(name)).splitlines(), 'orig', 'ours', n=2, lineterm=''):
        print(l)
