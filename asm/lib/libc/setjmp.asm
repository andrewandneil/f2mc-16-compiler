; setjmp, longjmp (C90 7.6): medium model (far code, near data), and the
; small model as mklib.py derives it (near calls: no PCB, lines marked
; ;@far dropped, ;@near lines used, RETP -> RET, arguments 2 lower).
; SPDX-License-Identifier: MIT
;
;   int  _setjmp(jmp_buf env)          (setjmp.h: #define setjmp _setjmp)
;   void longjmp(jmp_buf env, int val)
;
; jmp_buf is int[10]. _setjmp keeps what a C function must keep across a
; call (RW0, RW1, RW2, RW6, RW7 and the frame pointer RW3), the stack
; pointer as it is after _setjmp returns, and the return address:
;
;   +0 RW0   +2 RW1   +4 RW2   +6 RW3   +8 RW6   +10 RW7
;   +12 return PC   +14 return PCB   +16 SP   +18 unused
;
; longjmp puts these back, pushes the return address onto the restored
; stack and returns to it, so _setjmp seems to return again, with val
; (1 if val is 0). The arguments are at RW3+6 after LINK #0: the old RW3
; is at +0 and the return address (PC, then PCB) at +2.

	.PROGRAM	setjmp
	.SECTION	LIBCODE, CODE, ALIGN=1

	.GLOBAL	__setjmp, _longjmp
;@near-calls

__setjmp:
	LINK	#0
	MOVW	A, @RW3+6
	MOVW	RW4, A
	MOVW	A, RW0
	MOVW	@RW4+0, A
	MOVW	A, RW1
	MOVW	@RW4+2, A
	MOVW	A, RW2
	MOVW	@RW4+4, A
	MOVW	A, @RW3+0
	MOVW	@RW4+6, A
	MOVW	A, RW6
	MOVW	@RW4+8, A
	MOVW	A, RW7
	MOVW	@RW4+10, A
	MOVW	A, @RW3+2
	MOVW	@RW4+12, A
	MOVW	A, @RW3+4		;@far
	MOVW	@RW4+14, A		;@far
	MOVW	A, RW3
	ADDW	A, #6			;@far
;@near	ADDW	A, #4
	MOVW	@RW4+16, A
	MOVN	A, #0
	MOVW	@RW4+18, A
	UNLINK
	RETP

_longjmp:
	LINK	#0
	MOVW	A, @RW3+8
	BNE	L_val
	MOVN	A, #1
L_val:
	MOVW	RW5, A
	MOVW	A, @RW3+6
	MOVW	RW4, A
	MOVW	A, @RW4+0
	MOVW	RW0, A
	MOVW	A, @RW4+2
	MOVW	RW1, A
	MOVW	A, @RW4+4
	MOVW	RW2, A
	MOVW	A, @RW4+8
	MOVW	RW6, A
	MOVW	A, @RW4+10
	MOVW	RW7, A
	MOVW	A, @RW4+16
	MOVW	SP, A
	MOVW	A, @RW4+14		;@far
	PUSHW	A			;@far
	MOVW	A, @RW4+12
	PUSHW	A
	MOVW	A, @RW4+6
	MOVW	RW3, A
	MOVW	A, RW5
	RETP

	.END
