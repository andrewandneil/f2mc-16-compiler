/* a volatile read into a local kept in A past bit sets and clears, the
   read left in place (NOFWDVOLB; ext ethernet.c inNE2000again) */
__io volatile struct { unsigned char b0:1, b1:1, b2:1, b3:1, b4:1, b5:1, b6:1, b7:1; } IO_P0, IO_P2;
__io volatile unsigned char IO_D;
unsigned char gx;
unsigned char ib1(void) { unsigned char t; IO_P2.b5 = 0; while (IO_P0.b5 == 0); t = IO_D; IO_P2.b5 = 1; return t; }
unsigned char ib2(void) { unsigned char t; t = IO_D; IO_P2.b5 = 1; return t; }
unsigned char ib3(void) { unsigned char t; t = IO_D; IO_P2.b5 = 1; IO_P2.b4 = 0; return t; }
unsigned char ib4(void) { unsigned char t; t = IO_D; gx = 1; return t; }
unsigned int ib5(void) { unsigned int t; t = IO_D; IO_P2.b5 = 1; return t; }
unsigned char ib6(void) { unsigned char t; t = gx; IO_P2.b5 = 1; return t; }
unsigned char ib7(void) { unsigned char t = IO_D; IO_P2.b5 = 1; return t + 1; }
unsigned char ib8(void) { unsigned char t; t = IO_D; gx = t + 1; return gx; }
unsigned char ib9(void) { unsigned char t; t = IO_D; IO_P2.b5 = 1; gx = t; return 0; }
unsigned int ib10(void) { unsigned char t; t = IO_D; return gx + t; }
