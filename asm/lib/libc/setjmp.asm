; setjmp, longjmp (C90 7.6), for every memory model: written for far code
; (medium, large); mklib.py derives the near-code versions (small,
; compact) from the markers: lines ending ;@far go, ;@near lines are used,
; RETP becomes RET and the arguments are 2 lower. ;@nd-begin blocks and ;@fd
; lines are for near and far data. SPDX-License-Identifier: MIT
;
;   int  _setjmp(jmp_buf env)          (setjmp.h: #define setjmp _setjmp)
;   void longjmp(jmp_buf env, int val)
;
; jmp_buf is int[10]. _setjmp keeps what a C function must keep across a
; call (RW0, RW1, RW2, RW6, RW7 and the frame pointer RW3), the stack
; pointer as it is after _setjmp returns, and the return address:
;
;   +0 RW0   +2 RW1   +4 RW2   +6 RW3   +8 RW6   +10 RW7
;   +12 return PC   +14 return PCB (far code)   +16 SP   +18 scratch
;
; longjmp puts these back, pushes the return address onto the restored
; stack and returns to it, so _setjmp seems to return again, with val
; (1 if val is 0). env is reached through RL2 (RW4, RW5) as a 24-bit
; address: a near env with DTB's bank, a far one as it is passed. After
; LINK #0 the old RW3 is at RW3+0, the return address (PC, then PCB) at
; +2, the arguments from +6.

	.PROGRAM	setjmp
	.SECTION	LIBCODE, CODE, ALIGN=1

	.GLOBAL	__setjmp, _longjmp
;@near-calls

__setjmp:
	LINK	#0
;@nd-begin
	MOVW	A, @RW3+6
	MOVW	RW4, A
	MOV	A, DTB
	MOVW	RW5, A
;@nd-end
;@fd	MOVL	A, @RW3+6
;@fd	MOVL	RL2, A
	MOVW	A, RW0
	MOVW	@RL2+0, A
	MOVW	A, RW1
	MOVW	@RL2+2, A
	MOVW	A, RW2
	MOVW	@RL2+4, A
	MOVW	A, @RW3+0
	MOVW	@RL2+6, A
	MOVW	A, RW6
	MOVW	@RL2+8, A
	MOVW	A, RW7
	MOVW	@RL2+10, A
	MOVW	A, @RW3+2
	MOVW	@RL2+12, A
	MOVW	A, @RW3+4		;@far
	MOVW	@RL2+14, A		;@far
	MOVW	A, RW3
	ADDW	A, #6			;@far
;@near	ADDW	A, #4
	MOVW	@RL2+16, A
	MOVN	A, #0
	UNLINK
	RETP

_longjmp:
	LINK	#0
;@nd-begin
	MOVW	A, @RW3+6
	MOVW	RW4, A
	MOV	A, DTB
	MOVW	RW5, A
	MOVW	A, @RW3+8		; val
;@nd-end
;@fd	MOVL	A, @RW3+6
;@fd	MOVL	RL2, A
;@fd	MOVW	A, @RW3+10		; val
	BNE	L_val
	MOVN	A, #1
L_val:
	MOVW	@RL2+18, A		; kept there while the registers change
	MOVW	A, @RL2+0
	MOVW	RW0, A
	MOVW	A, @RL2+2
	MOVW	RW1, A
	MOVW	A, @RL2+4
	MOVW	RW2, A
	MOVW	A, @RL2+8
	MOVW	RW6, A
	MOVW	A, @RL2+10
	MOVW	RW7, A
	MOVW	A, @RL2+16
	MOVW	SP, A
	MOVW	A, @RL2+14		;@far
	PUSHW	A			;@far
	MOVW	A, @RL2+12
	PUSHW	A
	MOVW	A, @RL2+6
	MOVW	RW3, A
	MOVW	A, @RL2+18
	RETP

	.END
