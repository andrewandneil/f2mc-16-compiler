; start907: startup code for F2MC-16LX programs built with fcc907
; (medium model: far code, near data; mklib.py derives the small model's
; start907s from it: lines marked ;@far dropped, ;@near lines used).
;
; Written from the CPU's documented reset state (F2MC-16LX Programming
; Manual 3.x: ILM = 0, I = 0, S = 1, DTB = ADB = SSB = USB = 0, DPR = 01H,
; SSP not set) and the section names the compiler uses:
;
;   INIT      initialised variables (RAM); their values are in DCONST (ROM)
;   DIRINIT   initialised __direct variables; their values are in DIRCONST
;   DATA      variables without initial values: cleared
;   DIRDATA   __direct variables without initial values: cleared
;   DIR       cleared too, for compilers that put all __direct variables
;             in one section
;
; Link requirements:
;   - near data (INIT, DATA, the DIR sections) and STACK in one bank, the
;     bank DTB and SSB are set to;
;   - the direct sections in one 256-byte page: DPR is set to DIRDATA's;
;   - each initial-value section (DCONST, DIRCONST) within one bank;
;   - keep RAM 0180H-018FH free: this is register bank 0 (RP = 0).
;
; The reset vector and mode data are at FFFFDCH-FFFFDFH (MB90540/545
; hardware manual, 4.2 and 7.1.2); the mode data selects single-chip mode.

	.PROGRAM	start907

STACK_SIZE	.EQU	0x200		; bytes of system stack
MODE_DATA	.EQU	0x00		; M1 M0 = 00: single-chip mode

	.SECTION	DCONST, CONST, ALIGN=2
	.SECTION	DIRCONST, DIRCONST, ALIGN=2
	.SECTION	INIT, DATA, ALIGN=2
	.SECTION	DATA, DATA, ALIGN=2
	.SECTION	DIRINIT, DIR, ALIGN=2
	.SECTION	DIRDATA, DIR, ALIGN=2
dir_page:				; (PAGE takes a label, not a section name)
	.SECTION	DIR, DIR, ALIGN=2

	.SECTION	STACK, STACK, ALIGN=2
	.RES.B	STACK_SIZE
stack_top:

	.SECTION	RESVECT, CONST, LOCATE=0xFFFFDC
	.DATA.L	__start + (MODE_DATA << 24)

	.SECTION	CODE_start907, CODE, ALIGN=1
	.GLOBAL	__start
	.IMPORT	_main

__start:
	AND	CCR, #0xBF		; interrupts off (I = 0)
	MOV	ILM, #7			; once enabled, all levels are taken
	MOV	RP, #0			; register bank 0 (0180H)

	MOV	A, #BNKSEC STACK	; system stack
	MOV	SSB, A
	MOVW	A, #stack_top
	MOVW	SP, A			; S = 1 after reset: SP is SSP

	MOV	A, #BNKSEC DATA		; near data
	MOV	DTB, A
	MOV	A, #PAGE dir_page	; direct page
	MOV	DPR, A

; initialised variables: DCONST -> INIT, DIRCONST -> DIRINIT
	MOV	A, #BNKSEC DCONST
	MOV	ADB, A
	MOVW	A, #SIZEOF INIT
	MOVW	RW0, A
	MOVW	A, #INIT
	MOVW	A, #DCONST		; AH = destination, AL = source
	MOVSI	DTB, ADB

	MOV	A, #BNKSEC DIRCONST
	MOV	ADB, A
	MOVW	A, #SIZEOF DIRINIT
	MOVW	RW0, A
	MOVW	A, #DIRINIT
	MOVW	A, #DIRCONST
	MOVSI	DTB, ADB

; variables without initial values
	MOVW	A, #SIZEOF DATA
	MOVW	RW0, A
	MOVW	A, #DATA
	MOVN	A, #0			; AH = start, AL = fill byte
	FILSI	DTB

	MOVW	A, #SIZEOF DIRDATA
	MOVW	RW0, A
	MOVW	A, #DIRDATA
	MOVN	A, #0
	FILSI	DTB

	MOVW	A, #SIZEOF DIR
	MOVW	RW0, A
	MOVW	A, #DIR
	MOVN	A, #0
	FILSI	DTB

	CALLP	_main			;@far
;@near	CALL	_main
halt:
	BRA	halt			; main returned

	.END	__start
