; rtl907: a runtime library for F2MC-16LX programs built with fcc907.
; Written for the medium model (far code, near data); mklib.py derives the
; other models' versions from the markers (see variant() there).
;
; Written from specifications only: what each routine computes, where its
; arguments and results are, and what it must keep, as seen at the
; compiler's call sites (see asm/lib/README.md). Checked against the
; behaviour of the original library by running both in an emulator.
;
; Arithmetic helpers (called with CALLP, return with RETP):
;   MULL, MULUL   A = A * RL2            (low 32 bits; RL2 destroyed)
;   DIVUL, MODUL  A = A / RL2, A % RL2   (unsigned; RL2 destroyed)
;   DIVL, MODL    A = A / RL2, A % RL2   (signed; RL2 destroyed)
;   DIVW, MODW    AL = AH / AL, AH % AL  (signed 16-bit)
; Everything else is kept.
;
; Far data's block copy (called with CALLP in every model; the compiler
; copies doubles and structs with it when data are far):
;   MEMCPYFF      arguments pushed as: the count (a word), the source's
;                 far address, the destination's (each long pushed high
;                 word first); the caller removes them (ADDSP #10).
;                 RW4 and RW5 destroyed, as the original's; everything
;                 else kept.
;
; C functions (arguments on the stack as words, first argument at the
; lowest address; the caller removes them):
;   void *memcpy(void *d, const void *s, size_t n)
;   void *memset(void *d, int c, size_t n)
;   int   memcmp(const void *a, const void *b, size_t n)

	.PROGRAM	rtl907
	.SECTION	LIBCODE, CODE, ALIGN=1

	.GLOBAL	MULL, MULUL, DIVUL, MODUL, DIVL, MODL, DIVW, MODW, MEMCPYFF
;@nd-begin
	.GLOBAL	_memcpy, _memset, _memcmp
;@nd-end

; --- multiplication -----------------------------------------------------
; The low 32 bits of a product do not depend on the operands' signs:
; a * b = a.lo * b.lo + ((a.hi * b.lo + a.lo * b.hi) << 16)
MULL:
MULUL:
	PUSHW	(RW0)
	MOVW	RW0, A			; RW0 = a.lo
	SWAPW				; AL = a.hi
	MULUW	A, RW4			; A = a.hi * b.lo
	XCHW	A, RW5			; AL = b.hi, RW5 = (a.hi * b.lo).lo
	MULUW	A, RW0			; A = b.hi * a.lo
	ADDW	A, RW5			; AL = sum of the cross products
	MOVW	RW5, A
	MOVW	A, RW0			; AL = a.lo
	MULUW	A, RW4			; A = a.lo * b.lo
	SWAPW
	ADDW	A, RW5			; high word += cross products
	SWAPW
	POPW	(RW0)
	RETP

; --- 16-bit signed division ---------------------------------------------
; The quotient is rounded towards zero; the remainder has the sign of the
; dividend. The signed DIV/DIVW instructions are avoided (FASM907S warns
; that they are invalid on this CPU: W1805A); the magnitudes are divided
; with DIVU and the signs put back.
DIVW:
	PUSHW	(RW0-RW2)
	CALL	sdiv16
	MOVW	A, RW2
	ANDW	A, #1			; quotient negative?
	BEQ	divw_pos
	MOVW	A, RW1
	NEGW	A
	BRA	divw_out
divw_pos:
	MOVW	A, RW1			; AL = |quotient|
divw_out:
	POPW	(RW0-RW2)
	RETP

MODW:
	PUSHW	(RW0-RW2)
	CALL	sdiv16
	MOVW	A, RW2
	ANDW	A, #2			; dividend negative?
	BEQ	modw_pos
	MOVW	A, RW0
	NEGW	A
	BRA	modw_out
modw_pos:
	MOVW	A, RW0			; AL = |remainder|
modw_out:
	POPW	(RW0-RW2)
	RETP

; sdiv16: AH = dividend, AL = divisor. Out: RW1 = |quotient|,
; RW0 = |remainder|, RW2 bit 0 = signs differ, bit 1 = dividend negative.
sdiv16:
	MOVW	RW0, A			; d
	SWAPW
	MOVW	RW1, A			; n
	MOVW	RW2, #0
	MOVW	A, RW0
	BP	sdiv16_d
	NEGW	A
	MOVW	RW0, A
	MOVW	RW2, #1
sdiv16_d:
	MOVW	A, RW1
	BP	sdiv16_n
	NEGW	A
	MOVW	RW1, A
	MOVW	A, RW2
	XORW	A, #3
	MOVW	RW2, A
sdiv16_n:
	MOVN	A, #0
	MOVW	A, RW1			; A = |n| as a long
	DIVUW	A, RW0			; AL = quotient, RW0 = remainder
	MOVW	RW1, A
	RET

; --- 32-bit division ----------------------------------------------------
DIVUL:
	PUSHW	(RW0-RW3, RW6, RW7)
	MOVL	RL3, A
	MOVL	A, RL2
	BNE	divul_go
	MOVL	A, RL3			; divisor 0: the dividend is returned
	BRA	divul_out
divul_go:
	MOVL	A, RL3
	CALL	udiv
	MOVL	A, RL1			; quotient
divul_out:
	POPW	(RW0-RW3, RW6, RW7)
	RETP

MODUL:
	PUSHW	(RW0-RW3, RW6, RW7)
	CALL	udiv
	MOVL	A, RL3			; remainder
	POPW	(RW0-RW3, RW6, RW7)
	RETP

DIVL:
	PUSHW	(RW0-RW3, RW6, RW7)
	MOVL	RL3, A
	MOVL	A, RL2
	BNE	divl_go
	MOVL	A, RL3			; divisor 0: the dividend is returned
	BRA	divl_out
divl_go:
	MOVL	A, RL3
	CALL	sabs
	PUSHW	(RW0)			; the signs
	CALL	udiv
	POPW	(RW4)
	MOVW	A, RW4
	ANDW	A, #1			; quotient negative?
	BEQ	divl_pos
	MOVL	A, #0
	SUBL	A, RL1
	BRA	divl_out
divl_pos:
	MOVL	A, RL1
divl_out:
	POPW	(RW0-RW3, RW6, RW7)
	RETP

MODL:
	PUSHW	(RW0-RW3, RW6, RW7)
	CALL	sabs
	PUSHW	(RW0)
	CALL	udiv
	POPW	(RW4)
	MOVW	A, RW4
	ANDW	A, #2			; dividend negative?
	BEQ	modl_pos
	MOVL	A, #0
	SUBL	A, RL3
	BRA	modl_out
modl_pos:
	MOVL	A, RL3
modl_out:
	POPW	(RW0-RW3, RW6, RW7)
	RETP

; sabs: A = |A|, RL2 = |RL2|; RW0 bit 0 set if the quotient is negative
; (the signs differ), bit 1 if the dividend is negative. Uses RL1.
sabs:
	MOVW	RW0, #0
	MOVL	RL1, A			; the dividend
	MOVL	A, RL2
	BP	sabs_d
	MOVL	A, #0
	SUBL	A, RL2
	MOVL	RL2, A
	MOVW	RW0, #1
sabs_d:
	MOVL	A, RL1
	BP	sabs_n
	MOVL	A, #0
	SUBL	A, RL1
	MOVL	RL1, A
	MOVW	A, RW0
	XORW	A, #3
	MOVW	RW0, A
	MOVL	A, RL1
sabs_n:
	RET

; udiv: unsigned 32-bit division by shifting and subtracting.
; In: A = dividend, RL2 = divisor. Out: RL1 = quotient, RL3 = remainder.
; Uses RW1 as the bit counter. (RL1 is RW2:RW3, so the counter must not be
; RW2 or RW3; and R0-R7 overlay RW4-RW7, so no byte register is free.)
udiv:
	MOVL	RL1, A			; N: shifts left into the quotient
	MOVL	A, #0
	MOVL	RL3, A			; R = 0
	MOVW	RW1, #32
udiv_loop:
	MOVL	A, RL3
	ADDL	A, RL3			; R <<= 1
	MOVL	RL3, A
	MOVL	A, RL1
	ADDL	A, RL1			; N <<= 1; C = its top bit
	MOVL	RL1, A
	BNC	udiv_cmp
	MOVW	A, RW6
	ORW	A, #1			; into R
	MOVW	RW6, A
udiv_cmp:
	MOVL	A, RL3
	CMPL	A, RL2
	BLO	udiv_next
	SUBL	A, RL2			; R -= D; quotient bit 1
	MOVL	RL3, A
	MOVW	A, RW2
	ORW	A, #1
	MOVW	RW2, A
udiv_next:
	DWBNZ	RW1, udiv_loop
	RET

; --- far block copy -----------------------------------------------------
; A byte at a time through 24-bit addresses: the destination in RL0, the
; source in RL2, the count in RW6 (RW0, RW1, RW6, RW7 and A kept).
MEMCPYFF:
	LINK	#0
	PUSHW	A
	PUSHW	AH
	PUSHW	(RW0, RW1, RW6, RW7)
	MOVL	A, @RW3+6
	MOVL	RL0, A			; destination
	MOVL	A, @RW3+10
	MOVL	RL2, A			; source
	MOVW	A, @RW3+14
	MOVW	RW6, A			; count
	CMPW	A, #0
	BEQ	memcpyff_out
memcpyff_loop:
	MOV	A, @RL2
	MOV	@RL0, A
	MOVL	A, RL2
	ADDL	A, #1
	MOVL	RL2, A
	MOVL	A, RL0
	ADDL	A, #1
	MOVL	RL0, A
	DWBNZ	RW6, memcpyff_loop
memcpyff_out:
	POPW	(RW0, RW1, RW6, RW7)
	POPW	AH
	POPW	A
	UNLINK
	RETP

; --- memory functions ---------------------------------------------------
; After LINK #0 the arguments are at @RW3+6, +8 and +10 (RW3 addresses
; the stack bank by default). Near pointers address the DTB bank.
; The compiler calls the helpers above with CALLP in every model; the C
; functions below are called near in the small model, where mklib.py
; turns RETP into RET and moves the argument offsets down by 2. With far
; data (compact, large) they are left out: their pointers are far there,
; and the library has them from the C sources instead.
;@nd-begin
;@near-calls
_memcpy:
	LINK	#0
	PUSHW	(RW0)
	MOVW	A, @RW3+10
	MOVW	RW0, A			; n
	MOVW	A, @RW3+6		; d
	MOVW	A, @RW3+8		; AL = s, AH = d
	MOVSI	DTB, DTB
	MOVW	A, @RW3+6		; returns d
	POPW	(RW0)
	UNLINK
	RETP

_memset:
	LINK	#0
	PUSHW	(RW0)
	MOVW	A, @RW3+10
	MOVW	RW0, A			; n
	MOVW	A, @RW3+6		; d
	MOVW	A, @RW3+8		; AL = c, AH = d
	FILSI	DTB
	MOVW	A, @RW3+6		; returns d
	POPW	(RW0)
	UNLINK
	RETP

_memcmp:
	LINK	#0
	PUSHW	(RW0-RW2)
	MOVW	A, @RW3+6
	MOVW	RW0, A			; a
	MOVW	A, @RW3+8
	MOVW	RW1, A			; b
	MOVW	A, @RW3+10
	MOVW	RW2, A			; n
	MOVW	A, #0
	CMPW	A, RW2
	BEQ	memcmp_out		; n = 0: equal
memcmp_loop:
	MOV	A, @RW0+
	MOV	A, @RW1+		; AH = byte of a, AL = byte of b
	CMP	A
	BNE	memcmp_diff
	DWBNZ	RW2, memcmp_loop
	MOVW	A, #0
	BRA	memcmp_out
memcmp_diff:
	SUBW	A			; AL = AH - AL
memcmp_out:
	POPW	(RW0-RW2)
	UNLINK
	RETP

;@nd-end

	.END
