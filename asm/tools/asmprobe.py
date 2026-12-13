#!/usr/bin/env python3
"""Compares our assembler with FASM907S, line by line.

    asmprobe.py cmp FILE.asm...     assemble with both, compare each line's bytes
    asmprobe.py lst FILE.lst        print a FASM listing as line/loc/bytes/flag

FASM907S runs under Wine through tools/softune.sh; set SOFTUNE to the
Softune folder (a private prefix is best). Its listing (-l) gives each
source line's bytes, with relocated fields shown as zeros and flagged R
(relocatable) or I (external); our assembler's --dump gives the same.
"""
import os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SOFTUNE_SH = os.path.join(ROOT, 'tools', 'softune.sh')
OURS = os.path.join(ROOT, 'target', 'release', 'fasm907')
HEXCH = set('0123456789ABCDEF')


def parse_listing(path):
    """Returns {line: {'loc', 'hex', 'flag', 'err': [..]}} for the main file."""
    out = {}
    last = None
    in_src = False
    nest = 0
    with open(path, encoding='latin-1') as f:
        for raw in f:
            l = raw.rstrip('\r\n')
            if '- SOURCE LISTING -' in l:
                in_src = True
                continue
            if '- SECTION LISTING -' in l or '- CROSS REFERENCE' in l:
                in_src = False
                continue
            if not in_src:
                continue
            if l.startswith('***'):
                m = re.match(r'\*\*\* (.*?)\((\d+)\) (\S+): (.*)', l)
                if m and last is not None:
                    out[last]['err'].append(m.group(3) + ' ' + m.group(4))
                continue
            if l.startswith('SN LOC') or l.startswith('____') or l.startswith('FFMC-16'):
                continue
            # the line number is right-aligned to column 45; long data
            # lines run into its column, so read it from the right
            head, obj = l[:10], l[10:37]
            m = re.search(r'\s(\d+)$', l[:45]) if len(l) >= 45 else None
            if m:
                obj = l[10:m.start(1)]
            src = l[45:]
            lline = int(m.group(1)) if m else None
            if lline is not None:
                # lines of include files are nested: skip them
                last = lline
                rec = out.setdefault(lline, {'loc': None, 'hex': '', 'flag': '', 'err': [], 'src': src.strip()})
            elif last is None:
                continue
            else:
                rec = out[last]
            sm = re.match(r'([A-Z_][A-Z0-9_ ]) ([0-9A-F]{6})', head)
            if not sm:
                if head.strip() == '' and lline is None and rec['loc'] is not None:
                    # continuation of a long data line
                    rec['hex'] += ''.join(c for c in l[10:45] if c in HEXCH)
                continue
            if '<' in obj and '>' in obj:  # section header
                continue
            if '[' in obj:
                continue
            if rec['loc'] is None:
                rec['loc'] = int(sm.group(2), 16)
            body = obj.strip()
            flags = ''.join(c for c in body if c in 'RIS' and c not in HEXCH)
            hexs = ''.join(c for c in body if c in HEXCH)
            # letters R and I are not hex digits, so this keeps only bytes
            rec['hex'] += hexs
            for c in flags:
                if c not in rec['flag']:
                    rec['flag'] += c
    return out


def run_fasm(asm, extra=()):
    d = os.path.dirname(os.path.abspath(asm)) or '.'
    b = os.path.basename(asm)
    r = subprocess.run([SOFTUNE_SH, 'FASM907S.EXE', '-cpu', 'MB90F549G', '-l', *extra, b],
                       cwd=d, capture_output=True, text=True, encoding='latin-1')
    return os.path.join(d, os.path.splitext(b)[0] + '.lst')


def run_ours(asm, dump):
    r = subprocess.run([OURS, '-o', dump + '.obj', '--dump', dump, asm], capture_output=True,
                       text=True, encoding='latin-1')
    res = {}
    if os.path.exists(dump):
        for l in open(dump, encoding='latin-1'):
            f = l.rstrip('\n').split('\t')
            if len(f) < 5:
                continue
            n = int(f[0])
            rec = res.setdefault(n, {'loc': int(f[2], 16), 'hex': '', 'flag': ''})
            rec['hex'] += f[3]
            for c in f[4].strip():
                if c not in rec['flag']:
                    rec['flag'] += c
    errs = {}
    for l in r.stderr.splitlines():
        m = re.match(r'\*\*\* .*?\((\d+)\) (.*)', l)
        if m:
            errs.setdefault(int(m.group(1)), []).append(m.group(2))
    return res, errs


def cmp(files, fresh=False, quiet=False):
    tot = ok = 0
    bad = []
    for asm in files:
        lst = os.path.splitext(asm)[0] + '.lst'
        if fresh or not os.path.exists(lst) or os.path.getmtime(lst) < os.path.getmtime(asm):
            lst = run_fasm(asm)
        ref = parse_listing(lst)
        dump = os.path.splitext(asm)[0] + '.dump'
        ours, oerr = run_ours(asm, dump)
        src = open(asm, encoding='latin-1').read().split('\n')
        for n in sorted(set(ref) | set(ours)):
            r = ref.get(n, {'hex': '', 'flag': '', 'err': []})
            o = ours.get(n, {'hex': '', 'flag': ''})
            if not r['hex'] and not o['hex'] and not r.get('err') and n not in oerr:
                continue
            tot += 1
            rflag = ''.join(sorted(r['flag']))
            oflag = ''.join(sorted(o['flag']))
            rerr = any(not x.startswith('W') for x in r.get('err') or [])
            oe = any(not x.startswith('W') for x in oerr.get(n, []))
            if (rerr and oe) or (not rerr and not oe and r['hex'] == o['hex'] and rflag == oflag):
                ok += 1
            else:
                text = src[n - 1].strip() if n - 1 < len(src) else ''
                bad.append((asm, n, text, r['hex'], rflag, r.get('err'), o['hex'], oflag, oerr.get(n)))
    if not quiet:
        for (asm, n, text, rh, rf, re_, oh, of, oe) in bad:
            print(f'{os.path.basename(asm)}:{n}: {text}')
            print(f'    fasm {rh or "-"} {rf} {"; ".join(re_ or [])}')
            print(f'    ours {oh or "-"} {of} {"; ".join(oe or [])}')
    print(f'{ok}/{tot} lines match' + (f' ({100.0*ok/tot:.2f}%)' if tot else ''))
    return ok, tot, bad


def fasm_records(obj):
    """Data records of a FASM907S object: (section, offset, count). The
    object is a list of records: type, 16-bit length (whole record),
    payload, checksum; A0 selects a section, A2 holds data."""
    d = open(obj, 'rb').read()
    i, sec, out = 0, None, []
    while i + 3 <= len(d):
        t, n = d[i], (d[i + 1] << 8) | d[i + 2]
        p = d[i + 3:i + n - 1]
        if t == 0xA0:
            sec = (p[2] << 8) | p[3]
        elif t == 0xA2:
            out.append((sec, (p[0] << 8) | p[1], p[2]))
        if n == 0:
            break
        i += n
    return out


def our_records(obj):
    out = []
    for l in open(obj, encoding='latin-1'):
        f = l.split()
        if f and f[0] == 'DATA':
            out.append((int(f[1]), int(f[2], 16) & 0xFFFF, len(f[3]) // 2 if len(f) > 3 else 0))
    return out


def recs(files):
    """Compares data-record boundaries (needs the FASM .obj next to
    each source, as cmp leaves it)."""
    tot = ok = skipped = 0
    for asm in files:
        base = os.path.splitext(asm)[0]
        if not os.path.exists(base + '.obj'):
            run_fasm(asm)
        if not os.path.exists(base + '.obj'):
            skipped += 1  # FASM writes no object when there are errors
            continue
        a = fasm_records(base + '.obj')
        run_ours(asm, base + '.dump')
        b = our_records(base + '.dump.obj')
        tot += 1
        if a == b:
            ok += 1
        else:
            k = next((j for j in range(min(len(a), len(b))) if a[j] != b[j]), min(len(a), len(b)))
            print(f'{os.path.basename(asm)}: record {k}: fasm {a[k:k+2]} ours {b[k:k+2]} ({len(a)} vs {len(b)})')
    print(f'{ok}/{tot} files have the same data records' + (f' ({skipped} without a FASM object)' if skipped else ''))
    return ok == tot


def main():
    a = sys.argv[1:]
    if not a:
        print(__doc__)
        return 2
    if a[0] == 'cmp':
        fresh = '--fresh' in a
        quiet = '-q' in a
        files = [x for x in a[1:] if not x.startswith('-')]
        ok, tot, _ = cmp(files, fresh, quiet)
        return 0 if ok == tot else 1
    if a[0] == 'recs':
        return 0 if recs(a[1:]) else 1
    if a[0] == 'lst':
        for n, r in sorted(parse_listing(a[1]).items()):
            print(n, r['loc'], r['hex'], r['flag'], r['err'])
        return 0
    print(__doc__)
    return 2


if __name__ == '__main__':
    sys.exit(main())
