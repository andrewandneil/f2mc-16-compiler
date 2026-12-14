"""Model of the original single-precision helpers (fitted)."""
G = 8
def unpack(x):
    return x >> 31, x >> 23 & 255, (x & 0x7FFFFF) | 0x800000
def pack(s, e, M, ovf_or=True):
    """M has 24+G bits (top bit at 23+G); rounds to nearest even."""
    keep, rem = M >> G, M & ((1 << G) - 1)
    half = 1 << (G - 1)
    ovf = False
    if rem > half or rem == half and keep & 1:
        keep += 1
    if keep >> 24:
        keep >>= 1; e += 1; ovf = True
    if e >= 255: return s << 31 | 0x7F800000
    if e <= 0: return s << 31
    if ovf and ovf_or:
        return s << 31 | e << 23 | keep  # hidden bit OR-ed into the exponent
    return s << 31 | e << 23 | keep & 0x7FFFFF
def norm_(M, e):
    while not M >> (23 + G):
        M <<= 1; e -= 1
    return M, e
def add(a, b, ovf=True):
    sa, ea, ma = unpack(a); sb, eb, mb = unpack(b)
    if (eb, mb) > (ea, ma): sa, ea, ma, sb, eb, mb = sb, eb, mb, sa, ea, ma
    d = ea - eb
    A = ma << G; B = mb << G
    if d:
        lost = B & ((1 << min(d, 40)) - 1) if d < 40 else B
        B = (B >> d if d < 40 else 0) | (1 if lost else 0)
    M = A + B if sa == sb else A - B
    if M == 0: return 0
    e = ea
    if M >> (24 + G):
        M >>= 1; e += 1
    M, e = norm_(M, e)
    return pack(sa, e, M, ovf)
def mul(a, b, ovf=True):
    sa, ea, ma = unpack(a); sb, eb, mb = unpack(b)
    P = ma * mb
    sh = 48 - (24 + G)
    M = P >> sh | (1 if P & ((1 << sh) - 1) else 0)
    e = ea + eb - 127 + 1
    if M >> (24 + G): M = M >> 1 | M & 1; e += 1
    M, e = norm_(M, e)
    return pack(sa ^ sb, e, M, ovf)
def div(a, b, ovf=True):
    sa, ea, ma = unpack(a); sb, eb, mb = unpack(b)
    q, r = divmod(ma << (24 + G), mb)
    q |= 1 if r else 0
    e = ea - eb + 127 - 1
    if q >> (24 + G): q = q >> 1 | q & 1; e += 1
    q, e = norm_(q, e)
    return pack(sa ^ sb, e, q, ovf)

# ---------------------------------------------------------------- specials
def isnan(x): return (x >> 23 & 255) == 255 and x & 0x7FFFFF
def isinf(x): return (x >> 23 & 255) == 255 and not x & 0x7FFFFF
def iszero(x): return (x >> 23 & 255) == 0   # denormals count as zero
S = 0x80000000
def pack_e(s, e, M, ovf_or):
    # e == 0 packed as it is (mantissa bits only), below that zero
    keep, rem = M >> G, M & ((1 << G) - 1)
    half = 1 << (G - 1)
    ovf = False
    if rem > half or rem == half and keep & 1: keep += 1
    if keep >> 24: keep >>= 1; e += 1; ovf = True
    if e >= 255: return s << 31 | 0x7F800000
    if e < 0: return s << 31
    if ovf and ovf_or: return (s << 31 | e << 23 | keep) & 0xFFFFFFFF
    return s << 31 | e << 23 | keep & 0x7FFFFF
def FADD(a, b):
    if isnan(a): return a
    if isnan(b): return b
    if isinf(a):
        if isinf(b) and (a ^ b) & S: return a & S | 0x7F800001
        return a
    if isinf(b): return b
    if iszero(a) and iszero(b): return a & b & S
    if iszero(a): return b
    if iszero(b): return a
    sa, ea, ma = unpack(a); sb, eb, mb = unpack(b)
    if (eb, mb) > (ea, ma): sa, ea, ma, sb, eb, mb = sb, eb, mb, sa, ea, ma
    d = ea - eb
    A = ma << G; B = mb << G
    lost = B & ((1 << min(d, 40)) - 1) if d < 40 else B
    B = (B >> d if d < 40 else 0) | (1 if lost and d else 0)
    M = A + B if sa == sb else A - B
    if M == 0: return 0
    e = ea
    if M >> (24 + G): M >>= 1; e += 1
    M, e = norm_(M, e)
    return pack_e(sa, e, M, False)
def FSUB(a, b):
    return FADD(a, b ^ S)
def FMUL(a, b):
    if isnan(a): return a ^ (b & S)
    if isnan(b): return b
    s = (a ^ b) & S
    if isinf(a):
        if iszero(b): return s | 0x7F800001
        return s | 0x7F800000
    if isinf(b):
        if iszero(a): return b & S | 0x7F800001
        return s | 0x7F800000
    if iszero(a) or iszero(b): return s
    sa, ea, ma = unpack(a); sb, eb, mb = unpack(b)
    P = ma * mb
    sh = 48 - (24 + G)
    M = P >> sh | (1 if P & ((1 << sh) - 1) else 0)
    e = ea + eb - 127 + 1
    if M >> (24 + G): M = M >> 1 | M & 1; e += 1
    M, e = norm_(M, e)
    return pack_e(sa ^ sb, e, M, True)
def FDIV(a, b):
    if isnan(a) or isnan(b): return 0x7F800001
    s = (a ^ b) & S
    if isinf(a):
        return 0x7F800001 if isinf(b) else s | 0x7F800000
    if isinf(b): return s
    if iszero(b): return 0x7F800001 if iszero(a) else s | 0x7F800000
    if iszero(a): return s
    sa, ea, ma = unpack(a); sb, eb, mb = unpack(b)
    q, r = divmod(ma << (24 + G), mb)
    q |= 1 if r else 0
    e = ea - eb + 127 - 1
    if q >> (24 + G): q = q >> 1 | q & 1; e += 1
    q, e = norm_(q, e)
    return pack_e(sa ^ sb, e, q, True)
def FTOL(a):
    e = a >> 23 & 255
    if e < 127: return 0
    m = (a & 0x7FFFFF) | 0x800000
    sh = min(e - 150, 26)
    v = (m << sh if sh >= 0 else m >> -sh) & 0xFFFFFFFF
    if a & S: v = -v & 0xFFFFFFFF
    return v
def FTOI(a): return FTOL(a) & 0xFFFF
def FTOD(a):
    e = a >> 23 & 255
    if e == 0: return (a & S) << 32
    if e == 255:
        return 0x7FF1000000000000 if a & 0x7FFFFF else (a & S) << 32 | 0x7FF0000000000000
    return (a & S) << 32 | (e - 127 + 1023) << 52 | (a & 0x7FFFFF) << 29
def FCMP(a, b, c_in):
    """-> NZVC"""
    if iszero(a) and iszero(b): return 0b0100 | c_in
    if (a ^ b) & S: return 0b0001 if a & S else 0
    x, y = a & 0x7FFFFFFF, b & 0x7FFFFFFF
    if x == y: return 0b0100
    lt = (x < y) ^ bool(a & S)
    return 0b1001 if lt else 0
def FTEST(a, v_in):
    h = a >> 16
    if not h & 0x7FFF: return 0b0100 | v_in << 1
    r = h << 1 & 0xFFFF
    return (r >> 15) << 3 | (r == 0) << 2 | v_in << 1 | h >> 15
