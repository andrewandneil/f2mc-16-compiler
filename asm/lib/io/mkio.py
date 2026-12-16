#!/usr/bin/env python3
"""mkio.py: writes include/mb90540.h and asm/lib/io/mb90540.asm, the
MB90540/545-series I/O registers, from the table below.

The table was written from the Fujitsu "MB90540/545 Series Hardware
Manual" (CM44-10108): addresses from Appendix A ("I/O Maps", table A-1,
and table 21.3-1 for the CAN controllers), bit names from each register's
bit-configuration figure, noted against each block. Bits are listed as in
the figures, most significant first; '-' is an unused or reserved bit.

Each register is an object IO_<name>: a union of its byte (or word, or
bytes) and a 'bit' structure of one-bit fields, allocated from the least
significant bit as fcc907 and fcc907s both do. Macros give the plain
names: <name> for the byte or word, <name>_<bit> for a bit. Registers
from 0000H to 00FFH are __io (I/O direct addressing reaches only that
area, manual B.3); the others are near volatile objects in bank 0, so
DTB must be 0 to reach them through a near address.

The objects are defined in mb90540.asm, each in its own absolute
section; link its object (target/lib/mb90540.obj) with the program.

Usage: python3 asm/lib/io/mkio.py     (from the repository root)
SPDX-License-Identifier: MIT
"""
import os

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..', '..'))

# (address, name, bytes, bits or None, aliases, comment)
# bits: a string of names, most significant bit first, 8 per byte; for
# registers wider than a byte, the bytes from the highest address down.
R = []


def reg(addr, name, size, bits=None, alias=(), note=''):
    if bits is not None:
        b = bits.split()
        assert len(b) == 8 * size, (name, len(b))
    R.append((addr, name, size, bits, tuple(alias), note))


def word(addr, name, hi, lo, alias=(), note=''):
    reg(addr, name, 2, hi + ' ' + lo, alias, note)


# --- I/O ports (chapter 8, figures 8.2-1 to 8.2-6) ---
for i, p in enumerate('0123456789'):
    reg(0x00 + i, 'PDR' + p, 1, ' '.join(f'P{p}{b}' for b in range(7, -1, -1)), note='port data')
reg(0x0A, 'PDRA', 1, '- - - - - - - PA0', note='port data')
for i, p in enumerate('0123456789'):
    reg(0x10 + i, 'DDR' + p, 1, ' '.join(f'D{p}{b}' for b in range(7, -1, -1)), note='port direction')
reg(0x1A, 'DDRA', 1, '- - - - - - - DA0', note='port direction')
reg(0x1B, 'ADER', 1, 'ADE7 ADE6 ADE5 ADE4 ADE3 ADE2 ADE1 ADE0', note='analogue input enable')
for i in range(4):
    reg(0x1C + i, f'PUCR{i}', 1, ' '.join(f'PU{i}{b}' for b in range(7, -1, -1)), note='pull-up control')

# --- UART0 (chapter 18, figure 18.3-1 and after) ---
reg(0x20, 'UMC0', 1, 'PEN SBL MC1 MC0 SMDE RFC SCKE SOE', note='UART0 mode control')
reg(0x21, 'USR0', 1, 'RDRF ORFE PE TDRE RIE TIE RBF TBF', note='UART0 status')
reg(0x22, 'UIDR0', 1, 'D7 D6 D5 D4 D3 D2 D1 D0', ('UODR0',), 'UART0 input/output data')
reg(0x23, 'URD0', 1, 'BCH RC3 RC2 RC1 RC0 BCH0 P D8', note='UART0 rate and data')

# --- UART1 (chapter 19, figures 19.3-2 to 19.3-7, 19.4) ---
reg(0x24, 'SMR1', 1, 'MD1 MD0 CS2 CS1 CS0 - SCKE SOE', note='UART1 serial mode')
reg(0x25, 'SCR1', 1, 'PEN P SBL CL AD REC RXE TXE', note='UART1 serial control (bit 3 is A/D)')
reg(0x26, 'SIDR1', 1, 'D7 D6 D5 D4 D3 D2 D1 D0', ('SODR1',), 'UART1 input/output data')
reg(0x27, 'SSR1', 1, 'PE ORE FRE RDRF TDRE - RIE TIE', note='UART1 serial status')
reg(0x28, 'CDCR', 1, 'MD - - - DIV3 DIV2 DIV1 DIV0', note='UART1 prescaler control')
reg(0x29, 'SES1', 1, '- - - - - - - NEG', note='UART1 edge select')

# --- serial I/O (chapter 20) ---
reg(0x2B, 'SCDCR', 1, 'MD - - - DIV3 DIV2 DIV1 DIV0', note='serial I/O prescaler')
word(0x2C, 'SMCS', 'SMD2 SMD1 SMD0 SIE SIR BUSY STOP STRT', '- - - - MODE BDS SOE SCOE',
     note='serial mode control status')
reg(0x2E, 'SDR', 1, 'D7 D6 D5 D4 D3 D2 D1 D0', note='serial shift data')
reg(0x2F, 'SES2', 1, '- - - - - - - NEG', note='serial edge select')

# --- DTP/external interrupts (chapter 15) ---
reg(0x30, 'ENIR', 1, 'EN7 EN6 EN5 EN4 EN3 EN2 EN1 EN0', note='DTP/external interrupt enable')
reg(0x31, 'EIRR', 1, 'ER7 ER6 ER5 ER4 ER3 ER2 ER1 ER0', note='DTP/external interrupt request')
word(0x32, 'ELVR', 'LB7 LA7 LB6 LA6 LB5 LA5 LB4 LA4', 'LB3 LA3 LB2 LA2 LB1 LA1 LB0 LA0',
     note='request level setting')

# --- A/D converter (chapter 17) ---
reg(0x34, 'ADCS0', 1, 'MD1 MD0 ANS2 ANS1 ANS0 ANE2 ANE1 ANE0', note='A/D control status 0')
reg(0x35, 'ADCS1', 1, 'BUSY INT INTE PAUS STS1 STS0 STRT -', note='A/D control status 1')
reg(0x36, 'ADCR0', 1, 'D7 D6 D5 D4 D3 D2 D1 D0', note='A/D data 0')
reg(0x37, 'ADCR1', 1, 'SI0 ST1 ST0 CT1 CT0 - D9 D8', note='A/D data 1')

# --- 8/16-bit PPG (chapter 14, figures 14.3-2 to 14.3-4) ---
for u in range(4):
    a, e, o = 0x38 + 4 * u, 2 * u, 2 * u + 1
    reg(a, f'PPGC{e}', 1, f'PEN{e} - PE{e}0 PIE{e} PUF{e} - - -', note=f'PPG{e} operation mode control')
    reg(a + 1, f'PPGC{o}', 1, f'PEN{o} - PE{o}0 PIE{o} PUF{o} MD1 MD0 -', note=f'PPG{o} operation mode control')
    reg(a + 2, f'PPG{e}{o}', 1, 'PCS2 PCS1 PCS0 PCM2 PCM1 PCM0 - -', note=f'PPG unit {u} clock selection')

# --- input capture (chapter 12, figure 12.5-3) ---
for c in range(4):
    h, l = 2 * c + 1, 2 * c
    reg(0x4C + c, f'ICS{l}{h}', 1, f'ICP{h} ICP{l} ICE{h} ICE{l} EG{h}1 EG{h}0 EG{l}1 EG{l}0',
        note=f'input capture control status {l}/{h}')

# --- 16-bit reload timers (chapter 13, figure 13.3-2 and after) ---
for t in range(2):
    word(0x50 + 4 * t, f'TMCSR{t}', '- - - - CSL1 CSL0 MOD2 MOD1', 'MOD0 OUTE OUTL RELD INTE UF CNTE TRG',
         note=f'timer {t} control status')
    reg(0x52 + 4 * t, f'TMR{t}', 2, None, (f'TMRLR{t}',), f'timer {t} (read) / reload (write)')

# --- output compare (chapter 12, figures 12.4-x) ---
for c in range(2):
    h, l = 2 * c + 1, 2 * c
    reg(0x58 + 2 * c, f'OCS{l}', 1, f'ICP{h} ICP{l} ICE{h} ICE{l} - - CST{h} CST{l}',
        note=f'output compare control {l}')
    reg(0x59 + 2 * c, f'OCS{h}', 1, f'- - - CMOD OTE{h} OTE{l} OTD{h} OTD{l}',
        note=f'output compare control {h}')

# --- 16-bit free-running timer (chapter 12, figures 12.3-x) ---
word(0x6C, 'TCDT', 'T15 T14 T13 T12 T11 T10 T09 T08', 'T07 T06 T05 T04 T03 T02 T01 T00',
     note='timer counter data')
reg(0x6E, 'TCCS', 1, '- IVF IVFE STOP MODE CLR CLK1 CLK0', note='timer counter control status')
reg(0x6F, 'ROMM', 1, '- - - - - - - MI', note='ROM mirror function selection')

# --- CAN controllers (chapter 21, table 21.3-1, figures 21.6-1 to 21.6-24) ---
CAN16 = [('BVALR', 'BVAL'), ('TREQR', 'TREQ'), ('TCANR', 'TCAN'), ('TCR', 'TC'),
         ('RCR', 'RC'), ('RRTRR', 'RRTR'), ('ROVRR', 'ROVR'), ('RIER', 'RIE')]


def bits16(p):
    return (' '.join(f'{p}{b}' for b in range(15, 7, -1)), ' '.join(f'{p}{b}' for b in range(7, -1, -1)))


for n, base in ((0, 0x70), (1, 0x80)):
    for i, (r, p) in enumerate(CAN16):
        word(base + 2 * i, f'CAN{n}_{r}', *bits16(p), note=f'CAN{n}')

# --- low-power, clock, bus, watchdog, timebase, watch timer, flash ---
reg(0x9E, 'PACSR', 1, '- - - - AD1E - AD0E -', note='address detection control (chapter 23)')
reg(0x9F, 'DIRR', 1, '- - - - - - - R0', note='delayed interrupt request (chapter 16)')
reg(0xA0, 'LPMCR', 1, 'STP SLP SPL RST TMD CG1 CG0 -', note='low-power mode control (chapter 5)')
reg(0xA1, 'CKSCR', 1, 'SCM MCM WS1 WS0 SCS MCS CS1 CS0', note='clock selection (chapter 5)')
reg(0xA5, 'ARSR', 1, 'IOR1 IOR0 HMR1 HMR0 - - LMR1 LMR0', note='auto-ready function selection (chapter 7)')
reg(0xA6, 'HACR', 1, 'E23 E22 E21 E20 E19 E18 E17 E16', note='external address output control (chapter 7)')
reg(0xA7, 'ECSR', 1, 'CKE RYE HDE IOBS HMBS WRE LMBS -', note='bus control signal selection (chapter 7)')
reg(0xA8, 'WDTC', 1, 'PONR STBR WRST ERST SRST WTE WT1 WT0', note='watchdog timer control (chapter 10)')
reg(0xA9, 'TBTC', 1, '- - - TBIE TBOF TBR TBC1 TBC0', note='timebase timer control (chapter 9)')
reg(0xAA, 'WTC', 1, 'WDCS SCE WTIE WTOF WTR WTC2 WTC1 WTC0', note='watch timer control (chapter 11)')
reg(0xAE, 'FMCS', 1, 'INTE RDYINT WE RDY - LPM1 - LPM0', note='flash memory control status (chapter 24)')

# --- interrupt control registers (chapter 3, figure 3.5-x): bits 7-4 are
# ICS3-ICS0 when written and read as -, -, S1, S0 (see ICR_S0/ICR_S1) ---
for i in range(16):
    reg(0xB0 + i, f'ICR{i:02d}', 1, 'ICS3 ICS2 ICS1 ICS0 ISE IL2 IL1 IL0', note=f'interrupt control {i:02d}')

# --- address match detection (chapter 23) ---
reg(0x1FF0, 'PADR0', 3, None, note='program address detection 0')
reg(0x1FF3, 'PADR1', 3, None, note='program address detection 1')

# --- PPG reload registers, input capture and output compare data ---
for c in range(8):
    reg(0x3900 + 2 * c, f'PRLL{c}', 1, None, note=f'PPG{c} reload (low)')
    reg(0x3901 + 2 * c, f'PRLH{c}', 1, None, note=f'PPG{c} reload (high)')
for c in range(8):
    reg(0x3918 + 2 * c, f'IPCP{c}', 2, None, note=f'input capture data {c}')
for c in range(4):
    reg(0x3928 + 2 * c, f'OCCP{c}', 2, None, note=f'output compare {c}')

# --- CAN message buffers and control (chapter 21) ---
for n, buf, ctl in ((0, 0x3A00, 0x3B00), (1, 0x3C00, 0x3D00)):
    for x in range(16):
        reg(buf + 0x20 + 4 * x, f'CAN{n}_IDR{x}', 4,
            'ID4 ID3 ID2 ID1 ID0 - - - ID12 ID11 ID10 ID9 ID8 ID7 ID6 ID5 '
            'ID20 ID19 ID18 ID17 ID16 ID15 ID14 ID13 ID28 ID27 ID26 ID25 ID24 ID23 ID22 ID21',
            note=f'CAN{n} ID {x}')
    for x in range(16):
        word(buf + 0x60 + 2 * x, f'CAN{n}_DLCR{x}', '- - - - - - - -', '- - - - DLC3 DLC2 DLC1 DLC0',
             note=f'CAN{n} DLC {x}')
    for x in range(16):
        reg(buf + 0x80 + 8 * x, f'CAN{n}_DTR{x}', 8, None, note=f'CAN{n} data {x}')
    word(ctl + 0x00, f'CAN{n}_CSR', 'TS RS - - - NT NS1 NS0', 'TOE - - - - NIE - HALT', note=f'CAN{n} control status')
    reg(ctl + 0x02, f'CAN{n}_LEIR', 1, 'NTE TCE RCE - MBP3 MBP2 MBP1 MBP0', note=f'CAN{n} last event indicator')
    word(ctl + 0x04, f'CAN{n}_RTEC', 'TEC7 TEC6 TEC5 TEC4 TEC3 TEC2 TEC1 TEC0',
         'REC7 REC6 REC5 REC4 REC3 REC2 REC1 REC0', note=f'CAN{n} error counters')
    word(ctl + 0x06, f'CAN{n}_BTR', '- TS2_2 TS2_1 TS2_0 TS1_3 TS1_2 TS1_1 TS1_0',
         'RSJ1 RSJ0 PSC5 PSC4 PSC3 PSC2 PSC1 PSC0', note=f'CAN{n} bit timing (TS2.2 is TS2_2)')
    for i, (r, p) in enumerate((('IDER', 'IDE'), ('TRTRR', 'TRTR'), ('RFWTR', 'RFWT'), ('TIER', 'TIE'))):
        word(ctl + 0x08 + 2 * i, f'CAN{n}_{r}', *bits16(p), note=f'CAN{n}')
    reg(ctl + 0x10, f'CAN{n}_AMSR', 4,
        ' '.join(f'AMS{x}_{b}' for x in (15, 14, 13, 12) for b in (1, 0)) + ' ' +
        ' '.join(f'AMS{x}_{b}' for x in (11, 10, 9, 8) for b in (1, 0)) + ' ' +
        ' '.join(f'AMS{x}_{b}' for x in (7, 6, 5, 4) for b in (1, 0)) + ' ' +
        ' '.join(f'AMS{x}_{b}' for x in (3, 2, 1, 0) for b in (1, 0)),
        note=f'CAN{n} acceptance mask select (AMSx.y is AMSx_y)')
    for m in range(2):
        reg(ctl + 0x14 + 4 * m, f'CAN{n}_AMR{m}', 4,
            'AM4 AM3 AM2 AM1 AM0 - - - AM12 AM11 AM10 AM9 AM8 AM7 AM6 AM5 '
            'AM20 AM19 AM18 AM17 AM16 AM15 AM14 AM13 AM28 AM27 AM26 AM25 AM24 AM23 AM22 AM21',
            note=f'CAN{n} acceptance mask {m}')


def ctype(size):
    return {1: '__IO_BYTE', 2: '__IO_WORD'}.get(size)


def header():
    o = ['/* mb90540.h: I/O registers of the MB90540/545 series (F2MC-16LX).',
         ' * Generated by asm/lib/io/mkio.py from the hardware manual; see there.',
         ' * IO_<reg> is the register, <reg> its byte or word, <reg>_<bit> one bit.',
         ' * The objects are defined in mb90540.asm (target/lib/mb90540.obj). */',
         '#ifndef __MB90540_H__', '#define __MB90540_H__', '',
         'typedef unsigned char  __IO_BYTE;', 'typedef unsigned short __IO_WORD;', '']
    for addr, name, size, bits, alias, note in R:
        io = '__io ' if addr < 0x100 else ''
        t = ctype(size)
        o.append(f'/* {addr:06X}H {name}: {note} */')
        if bits is None:
            if t:
                o.append(f'extern {io}volatile {t} IO_{name};')
                for n in (name,) + alias:
                    o.append(f'#define {n} IO_{name}')
            else:
                o.append(f'extern {io}volatile __IO_BYTE IO_{name}[{size}];')
                for n in (name,) + alias:
                    o.append(f'#define {n} IO_{name}')
            o.append('')
            continue
        names = bits.split()
        # bytes from the highest address down: field order is from bit 0 of
        # the lowest byte
        groups = [names[i:i + 8] for i in range(0, len(names), 8)]
        groups.reverse()
        bt = t or '__IO_BYTE'
        fields = []
        for g in groups:
            for nm in reversed(g):
                fields.append(nm)
        if size > 2:
            o.append('typedef union {')
            o.append(f'    __IO_BYTE byte[{size}];')
            o.append(f'    __IO_WORD word[{size // 2}];')
        else:
            o.append('typedef union {')
            o.append(f'    {bt} {"byte" if size == 1 else "word"};')
        o.append('    struct {')
        unit = '__IO_BYTE' if size > 2 else bt
        line = []
        for f in fields:
            line.append(f'{unit} {f}:1;' if f != '-' else f'{unit} :1;')
        for i in range(0, len(line), 8):
            o.append('        ' + ' '.join(line[i:i + 8]))
        o.append('    } bit;')
        o.append(f'}} IO_{name}_t;')
        o.append(f'extern {io}volatile IO_{name}_t IO_{name};')
        what = 'byte' if size == 1 else 'word' if size == 2 else 'byte'
        for n in (name,) + alias:
            if size <= 2:
                o.append(f'#define {n} IO_{name}.{what}')
            else:
                o.append(f'#define {n} IO_{name}.byte')
            for f in fields:
                if f != '-':
                    o.append(f'#define {n}_{f} IO_{name}.bit.{f}')
        if name.startswith('ICR'):
            o.append(f'#define {name}_S0 IO_{name}.bit.ICS0   /* as read */')
            o.append(f'#define {name}_S1 IO_{name}.bit.ICS1')
        o.append('')
    o.append('#endif /* __MB90540_H__ */')
    return '\n'.join(o) + '\n'


def asm():
    o = ['; mb90540.asm: the I/O register objects of include/mb90540.h, each at',
         '; its address. Generated by asm/lib/io/mkio.py.', '',
         '\t.PROGRAM\tmb90540', '']
    for addr, name, size, bits, alias, note in R:
        kind = 'IO' if addr < 0x100 else 'DATA'
        o.append(f'\t.SECTION\tIOR_{name}, {kind}, LOCATE=0x{addr:04X}')
        o.append(f'\t.GLOBAL\t_IO_{name}')
        o.append(f'_IO_{name}:')
        o.append(f'\t.RES.B\t{size}')
    o.append('')
    o.append('\t.END')
    return '\n'.join(o) + '\n'


if __name__ == '__main__':
    # every address once
    seen = {}
    for addr, name, size, *_ in R:
        for a in range(addr, addr + size):
            assert a not in seen, (hex(a), name, seen[a])
            seen[a] = name
    open(os.path.join(ROOT, 'include', 'mb90540.h'), 'w').write(header())
    open(os.path.join(HERE, 'mb90540.asm'), 'w').write(asm())
    print(f'{len(R)} registers')
