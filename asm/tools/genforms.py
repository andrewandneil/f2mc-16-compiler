#!/usr/bin/env python3
"""Writes probe files covering the F2MC-16LX instruction forms.

    genforms.py OUTDIR [LINES_PER_FILE]

Each template from the instruction list of the F2MC-16LX programming
manual (appendix B) is expanded over every register, addressing mode and
a set of edge values. The files are assembled by FASM907S and by our
assembler (asmprobe.py cmp) and their bytes compared line by line.
"""
import itertools, os, sys

R = [f'R{i}' for i in range(8)]
RW = [f'RW{i}' for i in range(8)]
RL = [f'RL{i}' for i in range(4)]
DISPS = ['0', '1', '-1', '127', '-128', '128', '-129', '300', '-300', '0x7FFF', '0xFFFF', '_babs', '_fabs', '_loc', '_ext']
EAM = ([f'@RW{i}' for i in range(4)] + [f'@RW{i}+' for i in range(4)]
       + [f'@RW{i}+{d}' for i in range(8) for d in DISPS]
       + ['@RW0+RW7', '@RW1+RW7', '@PC+_loc', '@PC+_ext', '@PC+$', '@PC+100', '0x1234', '0x12', '_loc', '_ext', '_fwd', '_babs', '_fabs',
          '@RW4', '@RW7', 'D:0x1234', 'D:_ext']
       + [f'{b}:{x}' for b in ('ADB', 'DTB', 'PCB', 'SPB') for x in ('@RW0', '@RW1+4', '@RW3+300', '_ext', '@RW0+RW7')])
IMM8 = ['#0', '#1', '#4', '#15', '#16', '#127', '#128', '#255', '#256', '#-1', '#-128', '#-129', '#_ext', '#_loc', '#_babs', '#_fabs', "#'A'", '#bnksym _ext', '#bnksym _loc']
IMM16 = IMM8 + ['#0x7FFF', '#0x8000', '#0xFFFF', '#0x10000', '#-32768', '#-32769']
IMM32 = IMM16 + ['#0x12345678', '#0xFFFFFFFF', '#-2147483648']
IMM4 = ['#0', '#1', '#7', '#8', '#15', '#16', '#-1', '#_babs', '#_fabs', '#_ext']
DIR = ['S:0x12', 'S:0', 'S:0xFF', 'S:0x100', 'S:_ext', 'S:_loc', 'S:_babs', 'S:_fabs', 'S:_dir', 'ADB:S:0x12', 'DTB:S:_ext']
IO = ['I:0x12', 'I:0', 'I:0xFF', 'I:0x100', 'I:_ext', 'I:_babs', 'I:_fabs', 'PCB:I:0x12']
A16 = ['0x1234', '0x12', '_loc', '_ext', '_fwd', '_babs', '_fabs', 'D:0x1234', 'ADB:0x1234', 'DTB:_ext', '_ext+3', '_loc+2', '_dir', '0x123456']
A24 = ['0x123456', '0x1234', '_loc', '_ext', '_fwd', '_fabs', '_babs', '_ext+0x10000']
REL = ['$', '$+2', '$-2', '$+100', '$-100', '$+129', '$-126', '_ext', '_near', '_dsym']
BIT = ['S:0x20:3', 'S:0x20:0', 'S:0x20:7', 'S:0x20:8', 'S:_ext:2', 'I:0x10:7', 'I:_ext:1', '0x1234:5', '_ext:5', '_loc:3', '_fabs:1', '_babs:1',
       'ADB:0x1234:5', 'DTB:S:0x20:1', 'PCB:I:0x10:2']
RLD = [f'@RL{i}+{d}' for i in range(4) for d in ('0', '1', '-1', '127', '-128', '128', '_babs', '_fabs', '_ext')] + [f'@RL{i}' for i in range(4)]
RLISTS = ['(RW0)', '(RW7)', '(RW0,RW1)', '(RW0,RW1,RW4,RW5)', '(RW0-RW7)', '(RW2-RW4)', '(RW7,RW0)']
BANKS = ['PCB', 'DTB', 'ADB', 'SPB']
BRG = ['DTB', 'ADB', 'SSB', 'USB', 'DPR', 'PCB', 'SPB']

def ea(width):
    regs = {'B': R, 'W': RW, 'L': RL}[width]
    return regs + EAM

TEMPLATES = []
def T(fmt, **kw):
    TEMPLATES.append((fmt, kw))

# transfer, byte
for m in ('MOV', 'MOVX'):
    T(m + ' A,{x}', x=DIR + A16 + IO + R + IMM8 + ['@A', '@AL'] + RLD + ea('B') + BRG)
T('MOV {x},A', x=DIR + A16 + IO + R + ea('B') + RLD + BRG)
T('MOV {r},{x}', r=R, x=ea('B') + IMM8)
T('MOV {x},{r}', x=EAM, r=R)
T('MOV {x},{i}', x=IO + DIR + EAM + ['RP', 'ILM'], i=['#0x12', '#-1', '#_ext', '#300'])
T('MOV @AL,AH'); T('MOV @A,T'); T('MOVW @AL,AH'); T('MOVW @A,T')
T('MOVN A,{i}', i=IMM4)
T('XCH A,{x}', x=ea('B')); T('XCH {r},{x}', r=R, x=ea('B'))
# transfer, word/long
T('MOVW A,{x}', x=DIR + A16 + IO + RW + IMM16 + ['SP', '@A'] + RLD + ea('W'))
T('MOVW {x},A', x=DIR + A16 + IO + RW + ['SP'] + RLD + ea('W'))
T('MOVW {r},{x}', r=RW, x=ea('W') + IMM16)
T('MOVW {x},{r}', x=EAM, r=RW)
T('MOVW {x},{i}', x=IO + EAM + DIR, i=['#0x1234', '#-1', '#_ext', '#0x10000'])
T('XCHW A,{x}', x=ea('W') + ['T']); T('XCHW {r},{x}', r=RW, x=ea('W'))
T('MOVL A,{x}', x=ea('L') + IMM32); T('MOVL {x},A', x=ea('L'))
T('MOVEA {r},{x}', r=['A'] + RW, x=ea('W'))
# arithmetic
for m, w in (('ADD', 'B'), ('SUB', 'B'), ('ADDC', 'B'), ('SUBC', 'B'), ('CMP', 'B'), ('AND', 'B'), ('OR', 'B'), ('XOR', 'B'),
             ('ADDW', 'W'), ('SUBW', 'W'), ('ADDCW', 'W'), ('SUBCW', 'W'), ('CMPW', 'W'), ('ANDW', 'W'), ('ORW', 'W'), ('XORW', 'W'),
             ('ADDL', 'L'), ('SUBL', 'L'), ('CMPL', 'L'), ('ANDL', 'L'), ('ORL', 'L'), ('XORL', 'L'),
             ('MULU', 'B'), ('MULUW', 'W'), ('MUL', 'B'), ('MULW', 'W'), ('DIVU', 'B'), ('DIVUW', 'W'), ('DIV', 'B'), ('DIVW', 'W')):
    imms = {'B': IMM8, 'W': IMM16, 'L': IMM32}[w]
    T(m + ' A')
    T(m + ' A,{x}', x=ea(w) + imms + DIR[:3])
    T(m + ' {x},A', x=ea(w))
for m in ('ADDDC', 'SUBDC', 'NEG', 'NEGW', 'NOT', 'NOTW', 'ROLC', 'RORC', 'LSLW', 'LSRW', 'ASRW', 'SHLW', 'SHRW', 'EXT', 'EXTW', 'ZEXT', 'ZEXTW', 'SWAP', 'SWAPW'):
    T(m); T(m + ' A')
for m, w in (('INC', 'B'), ('DEC', 'B'), ('INCW', 'W'), ('DECW', 'W'), ('INCL', 'L'), ('DECL', 'L'), ('NEG', 'B'), ('NEGW', 'W'),
             ('NOT', 'B'), ('NOTW', 'W'), ('ROLC', 'B'), ('RORC', 'B')):
    T(m + ' {x}', x=ea(w))
for m in ('LSL', 'LSR', 'ASR', 'LSLW', 'LSRW', 'ASRW', 'LSLL', 'LSRL', 'ASRL', 'NRML', 'SHLW', 'SHRW'):
    T(m + ' A,{x}', x=['R0', 'R1', '#0', '#1', '#4', '#15', '#16'])
T('INC A'); T('DEC A'); T('INCW A'); T('DECW A'); T('INCL A'); T('DECL A')
T('ADDSP {i}', i=IMM16); T('LINK {i}', i=IMM8)
T('AND CCR,{i}', i=IMM8); T('OR CCR,{i}', i=IMM8)
# branches
for m in ('BZ', 'BEQ', 'BNZ', 'BNE', 'BC', 'BLO', 'BNC', 'BHS', 'BN', 'BP', 'BV', 'BNV', 'BT', 'BNT', 'BLT', 'BGE', 'BLE', 'BGT', 'BLS', 'BHI', 'BRA'):
    T(m + ' {t}', t=REL)
T('JMP {x}', x=['@A', 'PCB:@A'] + A16 + ['@' + x for x in RW + EAM[:20]] + ['@@RW0', '@@RW3+4', '@@RW0+RW7', '@_ext', '@0x1234'])
T('CALL {x}', x=A16 + ['@' + x for x in RW + EAM[:20]] + ['@@RW0', '@@RW3+4', '@_ext'])
T('JMPP {x}', x=A24 + ['@' + x for x in RL + EAM[:20]] + ['@@RW0', '@@RW3+4', '@_ext'])
T('CALLP {x}', x=A24 + ['@' + x for x in RL + EAM[:20]] + ['@@RW0', '@@RW3+4', '@_ext'])
T('CALLV {i}', i=IMM4); T('INT {x}', x=IMM8 + A16); T('INTP {x}', x=A24); T('INT9')
T('CBNE A,{i},{t}', i=['#0', '#0x12', '#_ext', '#300'], t=REL[:5] + ['_ext'])
T('CWBNE A,{i},{t}', i=['#0', '#0x1234', '#_ext'], t=REL[:5] + ['_ext'])
T('CBNE {x},#0x12,{t}', x=ea('B'), t=['$', '_ext'])
T('CWBNE {x},#0x1234,{t}', x=ea('W'), t=['$', '_ext'])
T('DBNZ {x},{t}', x=ea('B'), t=['$', '$+10', '_ext']); T('DWBNZ {x},{t}', x=ea('W'), t=['$', '$+10', '_ext'])
for m in ('RET', 'RETP', 'RETI', 'UNLINK', 'NOP', 'NCC', 'CMR', 'ADB', 'DTB', 'PCB', 'SPB'):
    T(m)
T('PUSHW {x}', x=['A', 'AH', 'PS', 'RW0'] + RLISTS); T('POPW {x}', x=['A', 'AH', 'PS', 'RW0'] + RLISTS)
T('JCTX @A')
T('MOV ILM,{i}', i=IMM8); T('MOV RP,{i}', i=IMM8)
# bits
for m in ('SETB', 'CLRB', 'WBTS', 'WBTC'):
    T(m + ' {b}', b=BIT)
T('MOVB A,{b}', b=BIT); T('MOVB {b},A', b=BIT)
for m in ('BBC', 'BBS', 'SBBS'):
    T(m + ' {b},{t}', b=BIT, t=['$', '$+50', '_ext'])
# strings
for m in ('MOVSI', 'MOVSD', 'MOVSWI', 'MOVSWD'):
    T(m + ' {a},{b}', a=BANKS, b=BANKS)
    T(m)
for m in ('SCEQI', 'SCEQD', 'SCWEQI', 'SCWEQD', 'FILSI', 'FILSWI'):
    T(m + ' {a}', a=BANKS)
    T(m)
# pseudo machine instructions
for m in ('BZ16', 'BEQ16', 'BNZ16', 'BNE16', 'BC16', 'BLO16', 'BNC16', 'BHS16', 'BN16', 'BP16', 'BV16', 'BNV16', 'BT16', 'BNT16',
          'BLT16', 'BGE16', 'BLE16', 'BGT16', 'BLS16', 'BHI16', 'BRA16'):
    T(m + ' {t}', t=REL)
for m in ('BBC16', 'BBS16'):
    T(m + ' {b},{t}', b=BIT[:6], t=['$', '$+200', '_ext'])
for m in ('CBNE16', 'CWBNE16', 'DBNZ16', 'DWBNZ16', 'SBBS16'):
    T(m + ' A,#1,{t}', t=['$', '_ext'])
for m in ('MV', 'MVW', 'MVL', 'MVX'):
    T(m + ' A,{i}', i=IMM32)
for m in ('MOVP', 'MOVPW', 'MOVPL', 'MOVPX'):
    T(m + ' A,{x}', x=['@A', '_ext', '0x123456', '_loc'])
    T(m + ' {x},A', x=['@A', '_ext', '0x123456'])


def expand():
    for fmt, kw in TEMPLATES:
        keys = list(kw)
        if not keys:
            yield fmt
            continue
        for combo in itertools.product(*(kw[k] for k in keys)):
            yield fmt.format(**dict(zip(keys, combo)))


HEAD = """\t.PROGRAM forms
\t.GLOBAL _ext
\t.SECTION DIRSEC, DIR, ALIGN=1
_dir:\t.RES.B 4
\t.SECTION DSEC, DATA, ALIGN=2
_dsym:\t.RES.B 4
\t.SECTION CODE, CODE, ALIGN=1
_loc:
_babs\t.EQU 0x34
"""
TAIL = """_fwd:
_fabs\t.EQU 0x56
\t.END
"""


def main():
    out = sys.argv[1]
    per = int(sys.argv[2]) if len(sys.argv) > 2 else 1500
    os.makedirs(out, exist_ok=True)
    lines = list(dict.fromkeys(expand()))
    n = 0
    for k in range(0, len(lines), per):
        with open(os.path.join(out, f'f{n:03d}.asm'), 'w') as f:
            f.write(HEAD)
            for j, l in enumerate(lines[k:k + per]):
                if j % 40 == 0:
                    f.write('_near:\n' if j == 0 else '')
                f.write('\t' + l + '\n')
            f.write(TAIL)
        n += 1
    print(f'{len(lines)} lines in {n} files')


if __name__ == '__main__':
    main()
