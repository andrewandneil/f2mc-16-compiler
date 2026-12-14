unsigned long gx; int gr; unsigned long gm; unsigned int gw; long gs; int gi;
void c1(void) { if ((unsigned int)gx) gr = 1; }
void c2(unsigned long x) { if ((unsigned int)x) gr = 1; }
void c3(unsigned long a, unsigned int b) { unsigned long x = (unsigned long)a * b; if ((unsigned int)x) gr = 1; }
void c4(unsigned long a) { unsigned long x = a * 3; gm = x; if ((unsigned int)x) gm |= 1; }
void c5(unsigned int a, unsigned int b) { unsigned long ll = (unsigned long)a * b; unsigned long m = ll >> 16; if ((unsigned int)ll) m |= 1; gm = m; }
void c6(void) { if ((unsigned char)gw) gr = 1; }
void c7(void) { if ((unsigned char)gx) gr = 1; }
void c8(void) { if (!(unsigned int)gx) gr = 1; }
void c9(void) { if ((int)gs) gr = 1; }
void c10(void) { if ((char)gi) gr = 1; }
void c11(void) { gr = (unsigned int)gx ? 1 : 2; }
void c12(void) { while ((unsigned int)gx) gx >>= 1; }
void c13(void) { if ((unsigned int)gx && gi) gr = 1; }
void c14(void) { gr = !(unsigned int)gx; }
void c15(void) { if ((unsigned int)(gx + gm)) gr = 1; }
