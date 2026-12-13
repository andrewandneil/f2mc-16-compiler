"""Double model, parametrised like sp.py (fit G and the quirks)."""
MB, EB = 52, 11
BIAS, TOP = 1023, 2047
S = 1 << 63
P = {'G': 11, 'dmask': 0xFF, 'dcut': 64, 'dcut_b': 0, 'carry_jam': True, 'add_ovf_or': False, 'mul_ovf_or': False, 'div_ovf_or': False, 'add_zmin': 1, 'muldiv_zmin': 0}
def unpack(x): return x >> 63, x >> 52 & 0x7FF, (x & ((1 << 52) - 1)) | 1 << 52
def isnan(x): return (x >> 52 & 0x7FF) == TOP and x & ((1 << 52) - 1)
def isinf(x): return (x >> 52 & 0x7FF) == TOP and not x & ((1 << 52) - 1)
def iszero(x): return (x >> 52 & 0x7FF) == 0
def norm_(M, e):
    G = P['G']
    while not M >> (MB + G):
        M <<= 1; e -= 1
    return M, e
def pack(s, e, M, ovf_or, zmin):
    G = P['G']
    keep, rem = M >> G, M & ((1 << G) - 1)
    half = 1 << (G - 1)
    ovf = False
    if rem > half or rem == half and keep & 1: keep += 1
    if keep >> (MB + 1): keep >>= 1; e += 1; ovf = True
    if e >= TOP: return s << 63 | TOP << 52
    if e < zmin: return s << 63
    if ovf and ovf_or: return (s << 63 | e << 52 | keep) & ((1 << 64) - 1)
    return s << 63 | e << 52 | keep & ((1 << 52) - 1)
NAN1 = 0x7FF0000000000001
def FADDL(a, b):
    G = P['G']
    if isnan(a): return a
    if isnan(b): return b
    if isinf(a):
        if isinf(b) and (a ^ b) & S: return a & S | NAN1
        return a
    if isinf(b): return b
    if iszero(a) and iszero(b): return a & b & S | a & 0xFFFFFFFFFFFF
    if iszero(a): return b
    if iszero(b): return a
    sa, ea, ma = unpack(a); sb, eb, mb = unpack(b)
    if (eb, mb) > (ea, ma): sa, ea, ma, sb, eb, mb = sb, eb, mb, sa, ea, ma
    d = ea - eb
    if d >= 40:
        d = d & 0xFF if d & 0xFF >= 40 else 999
    A = ma << G; B = mb << G
    if d >= P['dcut']:
        B = P['dcut_b']
    else:
        lost = B & ((1 << d) - 1)
        B = B >> d | (1 if lost else 0)
    M = A + B if sa == sb else A - B
    if M == 0: return 0
    e = ea
    if M >> (MB + 1 + G): M = M >> 1 | (M & 1 if P['carry_jam'] else 0); e += 1
    M, e = norm_(M, e)
    return pack(sa, e, M, P['add_ovf_or'], P['add_zmin'])
def FSUBL(a, b): return FADDL(a, b ^ S)
def FMULL(a, b):
    G = P['G']
    if isnan(a): return a
    if isnan(b): return b
    s = (a ^ b) & S
    if isinf(a): return a & S | NAN1 if iszero(b) else s | TOP << 52
    if isinf(b): return b & S | NAN1 if iszero(a) else s | TOP << 52
    if iszero(a) or iszero(b): return s
    sa, ea, ma = unpack(a); sb, eb, mb = unpack(b)
    Pr = ma * mb
    sh = 2 * (MB + 1) - (MB + 1 + G)
    M = Pr >> sh | (1 if Pr & ((1 << sh) - 1) else 0)
    e = ea + eb - BIAS + 1
    if M >> (MB + 1 + G): M = M >> 1 | M & 1; e += 1
    M, e = norm_(M, e)
    return pack(sa ^ sb, e, M, P['mul_ovf_or'], P['muldiv_zmin'])
NAND = 0x7FF1000000000000
def FDIVL(a, b):
    G = P['G']
    if isnan(a) or isnan(b): return NAND
    s = (a ^ b) & S
    if isinf(a): return NAND if isinf(b) else s | TOP << 52
    if isinf(b): return s
    if iszero(b): return NAND if iszero(a) else s | TOP << 52
    if iszero(a): return s
    sa, ea, ma = unpack(a); sb, eb, mb = unpack(b)
    q, r = divmod(ma << (MB + 1 + G), mb)
    q |= 1 if r else 0
    e = ea - eb + BIAS - 1
    if q >> (MB + 1 + G): q = q >> 1 | q & 1; e += 1
    q, e = norm_(q, e)
    return pack(sa ^ sb, e, q, P['div_ovf_or'], P['muldiv_zmin'])

def DTOL(a, cap=P.get('dtol_cap', 1100)):
    e = a >> 52 & 0x7FF
    if e < BIAS: return 0
    m = a & ((1 << 52) - 1) | 1 << 52
    sh = e - 1075
    v = m << min(sh, P.get('dtol_cap', 64)) if sh >= 0 else m >> -sh
    v &= 0xFFFFFFFF
    if a >> 63: v = -v & 0xFFFFFFFF
    return v
def DTOI(a): return DTOL(a) & 0xFFFF
def XTOD(v, signed, bits):
    if signed and v >> (bits - 1): s, v = 1, (1 << bits) - v
    else: s = 0
    if v == 0: return 0
    e = v.bit_length() - 1
    return s << 63 | (e + BIAS) << 52 | (v << (52 - e)) & ((1 << 52) - 1)
def DTOF(a):
    s = a >> 63; e = a >> 52 & 0x7FF; m = a & ((1 << 52) - 1)
    if e == TOP and m: return 0x7F810000
    if e == TOP: return s << 31 | 0x7F800000
    if e == 0: return s << 31
    E = e - 1023 + 127
    M = m | 1 << 52
    keep, rem = M >> 29, M & ((1 << 29) - 1)
    if rem > 1 << 28 or rem == 1 << 28 and keep & 1: keep += 1
    if keep >> 24: keep >>= 1; E += 1
    if E >= 255: return s << 31 | 0x7F800000
    if E <= 0: return s << 31
    return s << 31 | E << 23 | keep & 0x7FFFFF
