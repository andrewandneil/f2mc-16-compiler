"""A small F2MC-16LX emulator for differential testing of compiler output.

Runs one function of an assembly listing on a given machine state.  Only
the instructions the compilers emit for the fuzz programs are modelled.
User functions fw/fw2/fl are stubs that, like a real callee, may destroy
RW4, RW5 and AH.
"""
import re

M16, M32 = 0xFFFF, 0xFFFFFFFF


class EmuError(Exception):
    pass


def s16(v):
    v &= M16
    return v - 0x10000 if v & 0x8000 else v


def s32(v):
    v &= M32
    return v - 0x100000000 if v & 0x80000000 else v


def parse(text):
    """-> (funcs {name: [(op, args)]}, labels {name: (func, index)}, data [(label, size)])"""
    funcs, labels, data = {}, {}, []
    cur = None
    sec = None
    pending = []
    for raw in text.replace('\r', '').split('\n'):
        line = raw.split(';')[0].rstrip()
        if not line.strip():
            continue
        if not line.startswith('\t'):
            lab = line.rstrip(':')
            pending.append(lab)
            if sec == 'CODE':
                if lab.startswith('_') and cur is None or lab.startswith('_') and not lab.startswith('L_'):
                    if lab.startswith('_'):
                        cur = lab
                        funcs[cur] = []
                if cur is not None:
                    labels[lab] = (cur, len(funcs[cur]))
            continue
        parts = line.strip().split('\t', 1)
        op = parts[0]
        args = parts[1] if len(parts) > 1 else ''
        if op == '.SECTION':
            kind = args.split(',')[1].strip()
            sec = kind
            pending = []
            continue
        if op.startswith('.') or op.startswith('._'):
            if op in ('.RES.B', '.RES.H', '.RES.L', '.FRES.S', '.DATA.B', '.DATA.H', '.DATA.L', '.DATAB.B', '.SDATA', '.FDATA.S'):
                size = {'.RES.B': 1, '.RES.H': 2, '.RES.L': 4, '.FRES.S': 4, '.DATA.B': 1, '.DATA.H': 2, '.DATA.L': 4, '.FDATA.S': 4}.get(op)
                if op.startswith('.RES'):
                    size = size * int(args.split(',')[0])
                if op == '.DATAB.B':
                    size = int(args.split(',')[0])
                if op == '.SDATA':
                    size = 0
                for lab in pending:
                    data.append((lab, size))
                if pending:
                    pending = []
                elif data:
                    l, s = data[-1]
                    data[-1] = (l, s + size)
            continue
        if sec == 'CODE' and cur is not None:
            funcs[cur].append((op, args))
        pending = []
    return funcs, labels, data


class Machine:
    def __init__(self, funcs, labels, syms, mem, stubs):
        self.funcs, self.labels, self.syms = funcs, labels, syms
        self.mem = mem
        self.stubs = stubs
        self.A = 0          # 32 bits: AH:AL
        self.rw = [0] * 8
        self.sp = 0x7FF0
        self.N = self.Z = self.V = self.C = 0
        self.ncc = False
        self.steps = 0
        self.at_load = False   # the last instruction loaded A through @A
        self.watch = set()
        self.wreads = 0

    # --- memory
    def rb(self, a):
        # (reads of watched (volatile) addresses counted)
        if a & M16 in self.watch:
            self.wreads += 1
        return self.mem[a & M16]

    def wb(self, a, v):
        self.mem[a & M16] = v & 0xFF

    def rw16(self, a):
        return self.rb(a) | self.rb(a + 1) << 8

    def ww16(self, a, v):
        self.wb(a, v)
        self.wb(a + 1, v >> 8)

    def rl(self, a):
        return self.rw16(a) | self.rw16(a + 2) << 16

    def wl(self, a, v):
        self.ww16(a, v)
        self.ww16(a + 2, v >> 16)

    @property
    def AL(self):
        return self.A & M16

    @AL.setter
    def AL(self, v):
        self.A = (self.A & 0xFFFF0000) | (v & M16)

    @property
    def AH(self):
        return self.A >> 16

    @AH.setter
    def AH(self, v):
        self.A = (self.A & M16) | (v & M16) << 16

    def push(self, v):
        self.sp = (self.sp - 2) & M16
        self.ww16(self.sp, v)

    def pop(self):
        v = self.rw16(self.sp)
        self.sp = (self.sp + 2) & M16
        return v

    # --- operands
    def sym(self, s):
        s = s.strip()
        if s.startswith('S:'):
            s = s[2:]
        m = re.match(r'^([A-Za-z_]\w*)(?:\+(-?\d+))?$', s)
        if m and m.group(1) in self.syms:
            return (self.syms[m.group(1)] + int(m.group(2) or 0)) & M16
        if re.match(r'^-?\d+$', s):
            return int(s) & M16
        raise EmuError('symbol ' + s)

    def ea(self, o):
        """effective address of a memory operand"""
        o = re.sub(r'^(S|DTB|SPB|PCB|ADB):', '', o.strip())
        m = re.match(r'^@RW(\d)(?:\+(.*))?$', o)
        if m:
            base = self.rw[int(m.group(1))]
            d = m.group(2)
            off = 0
            if d:
                off = int(d) if re.match(r'^-?\d+$', d) else self.sym(d)
            return (base + off) & M16
        if o == '@A' or o == '@AL':
            return self.AL
        return self.sym(o)

    def reg(self, o):
        m = re.match(r'^RW(\d)$', o)
        if m:
            return ('rw', int(m.group(1)))
        m = re.match(r'^RL(\d)$', o)
        if m:
            return ('rl', int(m.group(1)))
        m = re.match(r'^R(\d)$', o)
        if m:
            return ('r', int(m.group(1)))
        return None

    def get(self, o, size):
        o = o.strip()
        if o.startswith('#'):
            v = o[1:]
            if re.match(r'^-?\d+$', v):
                return int(v) & ((1 << (8 * size)) - 1)
            return self.sym(v)
        if o == 'A':
            return self.AL if size == 2 else (self.AL & 0xFF if size == 1 else self.A)
        if o == 'AH':
            return self.AH
        if o == 'AL':
            return self.AL
        if o == 'SP':
            return self.sp
        r = self.reg(o)
        if r:
            k, n = r
            if k == 'rw':
                return self.rw[n] & ((1 << (8 * size)) - 1)
            if k == 'rl':
                return self.rw[2 * n] | self.rw[2 * n + 1] << 16
            if k == 'r':
                w = self.rw[4 + n // 2]
                return (w >> (8 * (n % 2))) & 0xFF
        a = self.ea(o)
        return {1: self.rb, 2: self.rw16, 4: self.rl}[size](a)

    def put(self, o, size, v):
        o = o.strip()
        if o == 'A':
            if size == 4:
                self.A = v & M32
            else:
                self.AL = v
            return
        if o == 'AH':
            self.AH = v
            return
        r = self.reg(o)
        if r:
            k, n = r
            if k == 'rw':
                self.rw[n] = v & M16
            elif k == 'rl':
                self.rw[2 * n] = v & M16
                self.rw[2 * n + 1] = (v >> 16) & M16
            else:
                w = self.rw[4 + n // 2]
                sh = 8 * (n % 2)
                self.rw[4 + n // 2] = (w & ~(0xFF << sh)) | ((v & 0xFF) << sh)
            return
        a = self.ea(o)
        {1: self.wb, 2: self.ww16, 4: self.wl}[size](a, v)

    def flags_nz(self, v, size):
        if self.ncc:
            return
        bits = 8 * size
        v &= (1 << bits) - 1
        self.N = (v >> (bits - 1)) & 1
        self.Z = int(v == 0)

    def flags_sub(self, a, b, size):
        """flags of a - b"""
        if self.ncc:
            return
        bits = 8 * size
        mask = (1 << bits) - 1
        r = (a - b) & mask
        self.C = int((a & mask) < (b & mask))
        sa, sb, sr = (a >> (bits - 1)) & 1, (b >> (bits - 1)) & 1, (r >> (bits - 1)) & 1
        self.V = int(sa != sb and sr != sa)
        self.N = sr
        self.Z = int(r == 0)

    def flags_add(self, a, b, size):
        if self.ncc:
            return
        bits = 8 * size
        mask = (1 << bits) - 1
        r = (a + b) & mask
        self.C = int((a & mask) + (b & mask) > mask)
        sa, sb, sr = (a >> (bits - 1)) & 1, (b >> (bits - 1)) & 1, (r >> (bits - 1)) & 1
        self.V = int(sa == sb and sr != sa)
        self.N = sr
        self.Z = int(r == 0)

    def cond(self, op):
        N, Z, V, C = self.N, self.Z, self.V, self.C
        return {
            'BRA': True, 'BEQ': Z, 'BZ': Z, 'BNE': not Z, 'BNZ': not Z,
            'BLT': N ^ V, 'BGE': not (N ^ V), 'BLE': Z or (N ^ V), 'BGT': not (Z or (N ^ V)),
            'BC': C, 'BLO': C, 'BNC': not C, 'BHS': not C, 'BHI': not (C or Z), 'BLS': C or Z,
            'BN': N, 'BP': not N,
        }[op]

    # --- execution
    def run(self, name, max_steps=20000):
        code = self.funcs[name]
        pc = 0
        callstack = []
        func = name
        while True:
            self.steps += 1
            if self.steps > max_steps:
                raise EmuError('step limit')
            if pc >= len(code):
                raise EmuError('fell off ' + func)
            op, args = code[pc]
            pc += 1
            ncc_now = self.ncc
            res = self.step(op, args)
            if ncc_now:
                self.ncc = False
            if res is None:
                continue
            kind, tgt = res
            if kind == 'jump':
                f, i = self.labels[tgt]
                if f != func:
                    raise EmuError('jump out of function')
                pc = i
            elif kind == 'ret':
                if not callstack:
                    return
                func, code, pc = callstack.pop()
            elif kind == 'call':
                if tgt in self.funcs:
                    callstack.append((func, code, pc))
                    self.push(0)
                    self.push(0)   # far return address (4 bytes)
                    func, code, pc = tgt, self.funcs[tgt], 0
                    # the callee's RETP pops 4 bytes
                else:
                    self.stub(tgt)

    def stub(self, f):
        name = f.lstrip('_')
        if name in self.stubs:
            # arguments: the first at SP (pushed last)
            args = lambda k: self.rw16(self.sp + 2 * k)
            r, size = self.stubs[name](args)
            if size == 4:
                self.A = r & M32
            else:
                self.AL = r
                self.AH = 0x1357
            self.rw[4], self.rw[5] = 0xDEAD, 0xBEEF
            self.flags_nz(r, size)
            return
        A, AH, AL = self.A, self.AH, self.AL
        RL2 = self.rw[4] | self.rw[5] << 16
        if name in ('DIVW', 'MODW'):
            if AL == 0:
                raise EmuError('div0')
            q = int(s16(AH) / s16(AL))
            r = s16(AH) - q * s16(AL)
            self.AL = q if name == 'DIVW' else r
        elif name in ('DIVL', 'MODL', 'DIVUL', 'MODUL'):
            if RL2 == 0:
                raise EmuError('div0')
            if name in ('DIVL', 'MODL'):
                q = int(s32(A) / s32(RL2))
                r = s32(A) - q * s32(RL2)
            else:
                q, r = A // RL2, A % RL2
            self.A = (q if name.startswith('DIV') else r) & M32
        elif name in ('MULL', 'MULUL'):
            self.A = (A * RL2) & M32
        else:
            raise EmuError('unknown call ' + f)

    def step(self, op, args):
        a = [x.strip() for x in re.split(r',(?![^(]*\))', args)] if args else []
        load_at = False
        try:
            return self._step(op, a)
        finally:
            pass

    def _step(self, op, a):
        # (Bcc16: the assembler's long-branch form of Bcc, same meaning)
        if op.endswith('16') and op[:-2] in ('BEQ', 'BZ', 'BNE', 'BNZ', 'BLT', 'BGE', 'BLE', 'BGT', 'BC', 'BLO', 'BNC', 'BHS', 'BHI', 'BLS', 'BN', 'BP'):
            op = op[:-2]
        sz = 2 if op.endswith('W') and op not in ('SWAP',) else (4 if op.endswith('L') and op not in ('CALL',) else 1)
        if op in ('NCC',):
            self.ncc = True
            return None
        if op == 'LINK':
            self.push(self.rw[3])
            self.rw[3] = self.sp
            self.sp = (self.sp - int(a[0][1:])) & M16
            return None
        if op == 'UNLINK':
            self.sp = self.rw[3]
            self.rw[3] = self.pop()
            return None
        if op in ('RETP', 'RET'):
            if op == 'RETP':
                self.pop()
                self.pop()
            return ('ret', None)
        if op in ('CALLP', 'CALL'):
            t = a[0]
            if t.startswith('@'):
                raise EmuError('indirect call')
            return ('call', t)
        if op == 'BRA' or op in ('BEQ', 'BZ', 'BNE', 'BNZ', 'BLT', 'BGE', 'BLE', 'BGT', 'BC', 'BLO', 'BNC', 'BHS', 'BHI', 'BLS', 'BN', 'BP'):
            return ('jump', a[0]) if self.cond(op) else None
        if op in ('CBNE', 'CBEQ', 'CWBNE', 'CWBEQ'):
            s = 2 if op.startswith('CW') else 1
            x = self.AL & (0xFF if s == 1 else M16)
            y = self.get(a[1], s)
            self.flags_sub(x, y, s)
            eq = x == y
            if (op.endswith('EQ') and eq) or (op.endswith('NE') and not eq):
                return ('jump', a[2])
            return None
        if op in ('PUSHW', 'POPW'):
            regs = a[0]
            if regs.startswith('('):
                lst = [x.strip() for x in regs[1:-1].split(',')]
            else:
                lst = [regs]
            if op == 'PUSHW':
                for r in lst:
                    self.push(self.get(r, 2) if r != 'AH' else self.AH)
            else:
                for r in reversed(lst):
                    v = self.pop()
                    if r == 'AH':
                        self.AH = v
                    elif r == 'A':
                        self.AL = v
                    else:
                        self.put(r, 2, v)
            return None
        if op == 'ADDSP':
            self.sp = (self.sp + int(a[0][1:])) & M16
            return None
        # transfers
        if op in ('MOV', 'MOVW', 'MOVX', 'MOVN', 'MOVL', 'MOVEA'):
            d, s = a
            size = {'MOV': 1, 'MOVX': 1, 'MOVW': 2, 'MOVN': 2, 'MOVL': 4, 'MOVEA': 2}[op]
            if op == 'MOVEA':
                v = self.ea(s)
            elif op == 'MOVN':
                v = int(s[1:])
            elif s == 'A' and size == 1:
                v = self.AL & 0xFF
            elif s == 'AH':
                v = self.AH
            else:
                v = self.get(s, size)
            if op == 'MOVX':
                v = v - 0x100 if v & 0x80 else v
                v &= M16
            if d == 'A':
                if size == 4:
                    self.A = v & M32
                    self.flags_nz(v, 4)
                else:
                    if s not in ('@A',):
                        self.AH = self.AL
                    self.AL = v
                    self.flags_nz(v, 1 if op == 'MOV' else 2)
                    self.at_load = s == '@A'
                    return None
            else:
                self.put(d, size if op != 'MOVX' else 1, v)
                if d == 'A' or s == 'A':
                    pass
            self.at_load = False
            return None
        if self.at_load and a == ['A'] and op in ('ADDW', 'SUBW', 'ANDW', 'ORW', 'XORW', 'CMPW', 'MULUW', 'MULW'):
            raise EmuError('AH used after an @A load')
        self.at_load = False
        if op in ('ADDW', 'SUBW', 'ANDW', 'ORW', 'XORW', 'ADDL', 'SUBL', 'ANDL', 'ORL', 'XORL', 'ADD', 'SUB', 'AND', 'OR', 'XOR'):
            size = 4 if op.endswith('L') else (2 if op.endswith('W') else 1)
            base = op.rstrip('WL') if size != 1 else op
            if len(a) == 1:
                # A: AL = AH op AL
                x, y, dst = self.AH, self.AL, 'A'
            else:
                dst = a[0]
                if dst == 'A':
                    x = self.A if size == 4 else (self.AL if size == 2 else self.AL & 0xFF)
                else:
                    x = self.get(dst, size)
                y = self.get(a[1], size) if a[1] != 'A' else (self.A if size == 4 else (self.AL if size == 2 else self.AL & 0xFF))
            mask = (1 << (8 * size)) - 1
            if base == 'ADD':
                r = x + y
                self.flags_add(x, y, size)
            elif base == 'SUB':
                r = x - y
                self.flags_sub(x, y, size)
            else:
                r = {'AND': x & y, 'OR': x | y, 'XOR': x ^ y}[base]
                self.flags_nz(r, size)
            r &= mask
            if dst == 'A' and size == 1:
                self.AL = r          # a byte result, zero-extended
            else:
                self.put(dst, size, r)
            return None
        if op in ('CMP', 'CMPW', 'CMPL'):
            size = {'CMP': 1, 'CMPW': 2, 'CMPL': 4}[op]
            if len(a) == 1:
                x, y = self.AH, self.AL
            else:
                x = self.A if size == 4 else (self.AL if size == 2 else self.AL & 0xFF)
                y = self.get(a[1], size)
            self.flags_sub(x, y, size)
            return None
        if op in ('NEGW', 'NOTW', 'NEG', 'NOT'):
            size = 2 if op.endswith('W') else 1
            mask = (1 << (8 * size)) - 1
            x = self.AL & mask
            r = (-x if op.startswith('NEG') else ~x) & mask
            if op.startswith('NEG'):
                self.flags_sub(0, x, size)
            else:
                self.flags_nz(r, size)
            self.AL = r
            return None
        if op in ('EXT', 'ZEXT'):
            x = self.AL & 0xFF
            self.AL = (x - 0x100 if (op == 'EXT' and x & 0x80) else x) & M16
            return None
        if op in ('EXTW', 'ZEXTW'):
            self.AH = (0xFFFF if (op == 'EXTW' and self.AL & 0x8000) else 0)
            return None
        if op == 'SWAP':
            x = self.AL
            self.AL = ((x & 0xFF) << 8) | (x >> 8)
            return None
        if op == 'SWAPW':
            self.A = ((self.A & M16) << 16) | (self.A >> 16)
            return None
        if op in ('LSLW', 'LSRW', 'ASRW', 'LSLL', 'LSRL', 'ASRL', 'LSL', 'LSR', 'ASR'):
            size = 4 if op.endswith('L') and op != 'LSL' else (2 if op.endswith('W') else 1)
            n = 1 if len(a) == 1 else self.get(a[1], 1)
            mask = (1 << (8 * size)) - 1
            x = (self.A if size == 4 else self.AL) & mask
            if op.startswith('LSL'):
                r = (x << n) & mask
            elif op.startswith('LSR'):
                r = x >> n
            else:
                sx = x - (1 << (8 * size)) if x >> (8 * size - 1) else x
                r = (sx >> n) & mask
            self.flags_nz(r, size)
            if size == 4:
                self.A = r
            else:
                self.AL = r
            return None
        if op in ('MULUW', 'MULU', 'MULW', 'MUL'):
            if len(a) == 1:
                x, y = self.AH, self.AL
            else:
                x, y = self.AL, self.get(a[1], 2)
            if op in ('MULU', 'MUL'):
                x, y = x & 0xFF, y & 0xFF
                if op == 'MUL':
                    x, y = (x - 256 if x & 128 else x), (y - 256 if y & 128 else y)
                self.AL = (x * y) & M16
                return None
            if op == 'MULW':
                x, y = s16(x), s16(y)
            self.A = (x * y) & M32
            return None
        if op in ('DIVUW', 'DIVU'):
            r = self.reg(a[1])
            dv = self.get(a[1], 2)
            if dv == 0:
                raise EmuError('div0')
            q, rem = divmod(self.A if op == 'DIVUW' else self.AL, dv)
            self.AL = q & M16
            self.put(a[1], 2, rem)
            return None
        if op in ('INCW', 'DECW', 'INC', 'DEC', 'INCL', 'DECL'):
            size = 2 if op.endswith('W') else (4 if op.endswith('L') else 1)
            x = self.get(a[0], size)
            r = x + (1 if op.startswith('INC') else -1)
            self.flags_nz(r, size)
            self.put(a[0], size, r)
            return None
        raise EmuError('unknown op %s %s' % (op, a))
