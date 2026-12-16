; rtlfp: the floating-point helpers fcc907 calls (medium model).
;
; Entry stubs only: each moves its operands into C arguments, calls the
; routine in rtlfpc.asm (compiled from rtlfpc.c by our fcc907) and puts the
; result where the compiler expects it.  Every helper keeps all registers
; but A, RW4 and RW5 (the C routines keep the rest).
;
; Single precision (called with CALLP, return with RETP):
;   FADD, FMUL, FDIV         A = A op RL2 (a subtraction is an
;                            addition of the negated operand: there
;                            is no FSUB, as in the original library)
;   FCMP                     flags of A compared with RL2 (C, Z: unsigned
;                            conditions; A kept)
;   FTEST                    flags of A against zero (A kept)
;   FTOI, FTOUI              AL = A converted
;   FTOL, FTOUL              A = A converted
;   ITOF, UITOF              A = AL converted
;   LTOF, ULTOF              A = A converted
;   FTOD                     the double of A pushed (8 bytes)
;
; Double precision (operands on the stack, the left one pushed first, each
; high long first; the helper pops them):
;   FADDL, FMULL, FDIVL          the result left on the stack in place of
;                                the left operand (8 bytes popped)
;   FCMPL                        flags of the left compared with the right
;                                (16 bytes popped)
;   FTESTL                       flags of the operand against zero
;   DTOI, DTOUI, DTOL, DTOUL     A = the operand converted (8 bytes popped)
;   DTOF                         A = the operand as a float
;   ITOD, UITOD, LTOD, ULTOD     A converted, pushed (8 bytes)
;
; The C routines take the doubles by near pointer to the stack: the stack
; and the data bank must be the same (bank 00, as after start907).

	.PROGRAM	rtlfp
	.SECTION	LIBCODE, CODE, ALIGN=1

	.GLOBAL	FADD, FMUL, FDIV, FCMP, FTEST
	.GLOBAL	FTOI, FTOUI, FTOL, FTOUL, ITOF, UITOF, LTOF, ULTOF, FTOD
	.IMPORT	_rtlfp_fadd, _rtlfp_fmul, _rtlfp_fdiv
	.IMPORT	_rtlfp_fcmp, _rtlfp_ftest, _rtlfp_ftoi, _rtlfp_ftol
	.IMPORT	_rtlfp_itof, _rtlfp_uitof, _rtlfp_ltof, _rtlfp_ultof
	.IMPORT	_rtlfp_ftod, _rtlfp_ftoc
	.GLOBAL	FADDL, FMULL, FDIVL, FCMPL, FTESTL
	.GLOBAL	DTOI, DTOUI, DTOL, DTOUL, DTOF, ITOD, UITOD, LTOD, ULTOD
	.IMPORT	_rtlfp_faddl, _rtlfp_fmull, _rtlfp_fdivl
	.IMPORT	_rtlfp_fcmpl, _rtlfp_ftestl, _rtlfp_dtoi, _rtlfp_dtol, _rtlfp_dtof
	.IMPORT	_rtlfp_itod, _rtlfp_uitod, _rtlfp_ltod, _rtlfp_ultod

; --- A = A op RL2: f(a, b), arguments pushed right to left ---------------
FADD:
	PUSHW	(RW5)
	PUSHW	(RW4)
	PUSHW	AH
	PUSHW	A			; a and b kept for the carry
	PUSHW	(RW5)
	PUSHW	(RW4)
	PUSHW	AH
	PUSHW	A
	CALLP	_rtlfp_fadd
	ADDSP	#8			; the call may change its arguments
	; C left set, as the original's FADD leaves it, but clear when the
	; sum cancelled to zero from a left operand that was not zero (run:
	; lib905m.lib in the emulator, gen_hflags.py)
	PUSHW	AH
	PUSHW	A
	MOVW	A, SP
	MOVW	RW4, A
	MOVW	A, @RW4+2
	ANDW	A, #7FFFH
	ORW	A, @RW4+0
	BNE	fadd_c1
	MOVW	A, @RW4+6
	ANDW	A, #7F80H
	BEQ	fadd_c1
	POPW	A
	POPW	AH
	ADDSP	#8
	AND	CCR, #0FEH
	RETP
fadd_c1:
	POPW	A
	POPW	AH
	ADDSP	#8
	OR	CCR, #1
	RETP


FMUL:
	PUSHW	(RW5)
	PUSHW	(RW4)
	PUSHW	AH
	PUSHW	A
	CALLP	_rtlfp_fmul
	ADDSP	#8
	; C left set, as the original's FMUL leaves it, but clear when the
	; product overflowed (gen_hflags.py)
	MOVL	RL2, A
	MOVW	A, RW5
	ANDW	A, #7F80H
	CMPW	A, #7F80H
	BEQ	fmul_c0
	MOVL	A, RL2
	OR	CCR, #1
	RETP
fmul_c0:
	MOVL	A, RL2
	AND	CCR, #0FEH
	RETP

FDIV:
	PUSHW	(RW5)
	PUSHW	(RW4)
	PUSHW	AH
	PUSHW	A			; a and b kept for the carry
	PUSHW	(RW5)
	PUSHW	(RW4)
	PUSHW	AH
	PUSHW	A
	CALLP	_rtlfp_fdiv
	ADDSP	#8			; the call may change its arguments
	; C set when either exponent is zero, or the quotient's exponent
	; before rounding (the dividend's plus 127 less the divisor's, less
	; one when its mantissa is the smaller) is below zero; clear
	; otherwise, an overflow too: as the original's FDIV leaves it
	; (gen_hflags.py and probes at the underflow edge)
	PUSHW	AH
	PUSHW	A			; the quotient, then a, then b
	MOVW	A, SP
	MOVW	RW4, A
	MOVW	A, @RW4+6
	ANDW	A, #7F80H
	BEQ	fdiv_c1
	ADDW	A, #3F80H
	MOVW	RW5, A
	MOVW	A, @RW4+10
	ANDW	A, #7F80H
	BEQ	fdiv_c1
	CMPW	A, RW5
	BHI	fdiv_c1
	BNE	fdiv_c0
	MOVW	A, @RW4+6		; the same: C set if a's mantissa is
	ANDW	A, #7FH			; below b's (the exponent goes below 0
	MOVW	RW5, A			; on normalising)
	MOVW	A, @RW4+10
	ANDW	A, #7FH
	CMPW	A, RW5
	BHI	fdiv_c1
	BNE	fdiv_c0
	MOVW	A, @RW4+4
	MOVW	RW5, A
	MOVW	A, @RW4+8
	CMPW	A, RW5
	BHI	fdiv_c1
fdiv_c0:
	POPW	A
	POPW	AH
	ADDSP	#8
	AND	CCR, #0FEH
	RETP
fdiv_c1:
	POPW	A
	POPW	AH
	ADDSP	#8
	OR	CCR, #1
	RETP

; --- flags: f(a, b, ps) gives the new PS; A is given back as it came ----
FCMP:
	PUSHW	PS
	PUSHW	(RW5)
	PUSHW	(RW4)
	PUSHW	AH
	PUSHW	A
	CALLP	_rtlfp_fcmp
	MOVW	RW4, A			; the new PS, into the PS argument
	MOVW	A, SP
	MOVW	RW5, A
	MOVW	@RW5+8, RW4
	POPW	A
	POPW	AH			; A as it came
	ADDSP	#4
	POPW	PS
	RETP

FTEST:
	PUSHW	PS
	PUSHW	AH
	PUSHW	A
	CALLP	_rtlfp_ftest
	MOVW	RW4, A
	MOVW	A, SP
	MOVW	RW5, A
	MOVW	@RW5+4, RW4
	POPW	A
	POPW	AH
	POPW	PS
	RETP

; --- conversions ---------------------------------------------------------
FTOI:
FTOUI:
	PUSHW	AH
	PUSHW	A			; kept for the carry
	PUSHW	AH
	PUSHW	A
	CALLP	_rtlfp_ftoi
	ADDSP	#4			; the call may change its argument
	BRA	ftoc

FTOL:
FTOUL:
	PUSHW	AH
	PUSHW	A			; kept for the carry
	PUSHW	AH
	PUSHW	A
	CALLP	_rtlfp_ftol
	ADDSP	#4			; the call may change its argument
; the carry the original leaves, from rtlfp_ftoc on the float as it came
; (rtlfpc.c says what was measured; the unsigned forms were not)
ftoc:
	PUSHW	AH
	PUSHW	A			; the result, then the float
	MOVW	A, SP
	MOVW	RW4, A
	MOVL	A, @RW4+4
	PUSHW	AH
	PUSHW	A
	CALLP	_rtlfp_ftoc
	ADDSP	#4
	CMPW	A, #0
	BNE	ftoc_c1
	POPW	A
	POPW	AH
	ADDSP	#4
	AND	CCR, #0FEH
	RETP
ftoc_c1:
	POPW	A
	POPW	AH
	ADDSP	#4
	OR	CCR, #1
	RETP

ITOF:
	PUSHW	A
	CALLP	_rtlfp_itof
	ADDSP	#2
	RETP

UITOF:
	PUSHW	A
	CALLP	_rtlfp_uitof
	ADDSP	#2
	RETP

LTOF:
	PUSHW	AH
	PUSHW	A			; kept for the carry
	PUSHW	AH
	PUSHW	A
	CALLP	_rtlfp_ltof
	ADDSP	#4			; the call may change its argument
	; C set but for 0 and 80000000H, as the original's LTOF leaves it
	; (gen_hflags.py)
	PUSHW	AH
	PUSHW	A			; the float, then the long
	MOVW	A, SP
	MOVW	RW4, A
	MOVW	A, @RW4+6
	ANDW	A, #7FFFH
	ORW	A, @RW4+4
	POPW	A
	POPW	AH
	BEQ	ltof_c0
	ADDSP	#4
	OR	CCR, #1
	RETP
ltof_c0:
	ADDSP	#4
	AND	CCR, #0FEH
	RETP

ULTOF:
	PUSHW	AH
	PUSHW	A
	CALLP	_rtlfp_ultof
	ADDSP	#4
	RETP

; --- float to double: eight bytes made below the return address, which
; moves down over them ------------------------------------------------------
FTOD:
	ADDSP	#-8
	PUSHW	PS			; the flags as they came
	PUSHW	AH
	PUSHW	A			; SP+6: the new place of the return address
	MOVW	A, SP
	MOVW	RW4, A
	MOVW	RW5, @RW4+14		; the return address, from SP+14
	MOVW	@RW4+6, RW5
	MOVW	RW5, @RW4+16
	MOVW	@RW4+8, RW5
	MOVW	A, RW4
	ADDW	A, #10			; r: the double's place
	PUSHW	A
	CALLP	_rtlfp_ftod		; (r, a): a is already on the stack
	ADDSP	#2
	POPW	A
	POPW	A			; a's high word
	MOVW	RW4, A
	; a zero (or denormal) converted leaves C as it came, as the
	; original's FTOD does (gen_hflags.py; fuzz seed 965: FMUL, FTOD of
	; 0.0, then FCMPL of two zeros, which keeps C); any other float
	; leaves its bit 19 in C
	ANDW	A, #7F80H
	BEQ	ftod_z
	ADDSP	#2
	MOVW	A, RW4
	ANDW	A, #8
	BNE	ftod_c1
	AND	CCR, #0FEH
	RETP
ftod_c1:
	OR	CCR, #1
	RETP
ftod_z:
	POPW	PS
	RETP

; --- double arithmetic: f(r, a, b), r the left operand's place -------------
FADDL:
	MOVW	A, SP
	ADDW	A, #4			; the right operand
	PUSHW	A
	ADDW	A, #8			; the left, and the result over it
	PUSHW	A
	PUSHW	A
	CALLP	_rtlfp_faddl
	ADDSP	#6
	BRA	dpop8
FMULL:
	MOVW	A, SP
	ADDW	A, #4			; the right operand
	PUSHW	A
	ADDW	A, #8			; the left, and the result over it
	PUSHW	A
	PUSHW	A
	CALLP	_rtlfp_fmull
	ADDSP	#6
	BRA	dpop8
FDIVL:
	MOVW	A, SP
	ADDW	A, #4			; the right operand
	PUSHW	A
	ADDW	A, #8			; the left, and the result over it
	PUSHW	A
	PUSHW	A
	CALLP	_rtlfp_fdivl
	ADDSP	#6
	BRA	dpop8

; the return address moved up over the right operand, which is dropped
dpop8:
	MOVW	A, SP
	MOVW	RW4, A
	MOVW	A, @RW4+0
	MOVW	@RW4+8, A
	MOVW	A, @RW4+2
	MOVW	@RW4+10, A
	ADDSP	#8
	AND	CCR, #0FEH		; C clear, as the original leaves it
	RETP

; --- double flags: f(a, b, ps) gives the new PS ------------------------------
FCMPL:
	PUSHW	PS
	MOVW	A, SP
	MOVW	RW4, A
	MOVW	A, @RW4+0		; PS as it came
	PUSHW	A
	MOVW	A, RW4
	ADDW	A, #6			; the right operand
	PUSHW	A
	ADDW	A, #8			; the left
	PUSHW	A
	CALLP	_rtlfp_fcmpl
	ADDSP	#6
	MOVW	RW4, A			; the new PS, under the return address
	MOVW	A, SP			; at the top of the operands
	MOVW	RW5, A
	MOVW	A, @RW5+2
	MOVW	@RW5+18, A
	MOVW	A, @RW5+4
	MOVW	@RW5+20, A
	MOVW	@RW5+16, RW4
	ADDSP	#16
	POPW	PS
	RETP

FTESTL:
	PUSHW	PS
	MOVW	A, SP
	MOVW	RW4, A
	MOVW	A, @RW4+0
	PUSHW	A
	MOVW	A, RW4
	ADDW	A, #6
	PUSHW	A
	CALLP	_rtlfp_ftestl
	ADDSP	#4
	MOVW	RW4, A
	MOVW	A, SP
	MOVW	RW5, A
	MOVW	A, @RW5+2
	MOVW	@RW5+10, A
	MOVW	A, @RW5+4
	MOVW	@RW5+12, A
	MOVW	@RW5+8, RW4
	ADDSP	#8
	POPW	PS
	RETP

; --- double to integer or float: f(a), the result in A, 8 bytes popped ------
DTOI:
	MOVW	A, SP
	ADDW	A, #4
	PUSHW	A
	CALLP	_rtlfp_dtoi
	ADDSP	#2
	BRA	dret8
DTOUI:
	MOVW	A, SP
	ADDW	A, #4
	PUSHW	A
	CALLP	_rtlfp_dtoi
	ADDSP	#2
	BRA	dret8
DTOL:
	MOVW	A, SP
	ADDW	A, #4
	PUSHW	A
	CALLP	_rtlfp_dtol
	ADDSP	#2
	BRA	dret8
DTOUL:
	MOVW	A, SP
	ADDW	A, #4
	PUSHW	A
	CALLP	_rtlfp_dtol
	ADDSP	#2
	BRA	dret8
DTOF:
	MOVW	A, SP
	ADDW	A, #4
	PUSHW	A
	CALLP	_rtlfp_dtof
	ADDSP	#2
	BRA	dret8

; A kept while the return address moves up over the operand
dret8:
	PUSHW	AH
	PUSHW	A
	MOVW	A, SP
	MOVW	RW4, A
	MOVW	A, @RW4+4
	MOVW	@RW4+12, A
	MOVW	A, @RW4+6
	MOVW	@RW4+14, A
	POPW	A
	POPW	AH
	ADDSP	#8
	AND	CCR, #0FEH		; C clear, as the original leaves it
	RETP

; --- integer to double: f(r, v), eight bytes made under the return address,
; which moves down over them --------------------------------------------------
ITOD:
	ADDSP	#-8
	PUSHW	PS
	PUSHW	A
	MOVW	A, SP
	MOVW	RW4, A
	MOVW	A, @RW4+12
	MOVW	@RW4+4, A
	MOVW	A, @RW4+14
	MOVW	@RW4+6, A
	MOVW	A, RW4
	ADDW	A, #8		; r: where the return address was
	PUSHW	A
	CALLP	_rtlfp_itod
	ADDSP	#4
	BRA	dcarry

UITOD:
	ADDSP	#-8
	PUSHW	PS
	PUSHW	A
	MOVW	A, SP
	MOVW	RW4, A
	MOVW	A, @RW4+12
	MOVW	@RW4+4, A
	MOVW	A, @RW4+14
	MOVW	@RW4+6, A
	MOVW	A, RW4
	ADDW	A, #8		; r: where the return address was
	PUSHW	A
	CALLP	_rtlfp_uitod
	ADDSP	#4
	BRA	dcarry

LTOD:
	ADDSP	#-8
	PUSHW	PS
	PUSHW	AH
	PUSHW	A
	MOVW	A, SP
	MOVW	RW4, A
	MOVW	A, @RW4+14
	MOVW	@RW4+6, A
	MOVW	A, @RW4+16
	MOVW	@RW4+8, A
	MOVW	A, RW4
	ADDW	A, #10		; r: where the return address was
	PUSHW	A
	CALLP	_rtlfp_ltod
	ADDSP	#6
	BRA	dcarry

ULTOD:
	ADDSP	#-8
	PUSHW	PS
	PUSHW	AH
	PUSHW	A
	MOVW	A, SP
	MOVW	RW4, A
	MOVW	A, @RW4+14
	MOVW	@RW4+6, A
	MOVW	A, @RW4+16
	MOVW	@RW4+8, A
	MOVW	A, RW4
	ADDW	A, #10		; r: where the return address was
	PUSHW	A
	CALLP	_rtlfp_ultod
	ADDSP	#6
	BRA	dcarry

; the carry an integer-to-double conversion leaves: A is 2 for the carry
; it was called with (the PS it pushed), else the carry itself
dcarry:
	CMPW	A, #2
	BEQ	dcarry_k
	ADDSP	#2
	CMPW	A, #0
	BNE	dcarry_1
	AND	CCR, #0FEH
	RETP
dcarry_1:
	OR	CCR, #1
	RETP
dcarry_k:
	POPW	PS
	RETP

	.END
