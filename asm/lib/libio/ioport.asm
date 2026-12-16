; ioport: the I/O port area of the simulator low-level library.
; Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
;
; One byte per file number: file n reads and writes the byte at IOPORT+n
; (Softune C compiler manual, "Simulator debugger low-level function
; library": the first three bytes are standard input, output and error;
; five files at most). The section is an absolute I/O section at 0, as in
; the original library (probe: FLNK907S map, IOPORT IO ABS 0000-0004).

	.PROGRAM	ioport
	.SECTION	IOPORT, IO, LOCATE=0x0000
	.GLOBAL	__ioport
__ioport:
	.RES.B	5
	.END
