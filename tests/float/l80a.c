/* long times 0x10000 as << 16 (NOMUL16SW); a widened word shifted by 16 extended once at every level (NOSHL16ZZO); a shifted or masked long before a widened word, left first (NOLOPFIRST1) */
unsigned long gu; long gl;
unsigned int gi; int gs; unsigned char gc;
void q1(unsigned long a) { gu = a << 16; }
void q2(unsigned long a) { gu = a * 0x10000UL; }
void q3(long a) { gl = a << 16; }
void q4(unsigned long a) { gu = a >> 16; }
void q5(long a) { gl = a >> 16; }
void q6(unsigned long a) { gu = a << 17; }
void q7(unsigned long a) { gu = a * 65536L; }
void q8(unsigned long a) { gu = a << 8; }
void q9(long a) { gl = a * 65536L; }
void qa(unsigned long a) { a *= 0x10000UL; gu = a; }
void qb(unsigned int a) { gu = (unsigned long)a * 0x10000UL; }
void z1(unsigned int a) { gu = (unsigned long)a << 16; }
void z2(int a) { gl = (long)a << 16; }
void z3(void) { gu = (unsigned long)gi << 16; }
void z4(void) { gl = (long)gs << 16; }
void z5(void) { gu = (unsigned long)gc << 16; }
void z6(unsigned int a) { gu = ((unsigned long)a << 16) | 5; }
unsigned long z7(unsigned int a, unsigned int b) { return ((unsigned long)a << 16) + b; }
unsigned long o1(unsigned int a, unsigned int b) { return ((unsigned long)a << 16) + b; }
unsigned long o2(unsigned long a, unsigned int b) { return (a << 3) + b; }
unsigned long o3(unsigned long a, unsigned int b) { return (a << 16) + b; }
unsigned long o4(unsigned int a, unsigned int b) { return ((unsigned long)a << 8) + b; }
unsigned long o5(unsigned int a, unsigned int b) { return ((unsigned long)a << 16) | b; }
unsigned long o6(unsigned int a, unsigned long b) { return ((unsigned long)a << 16) + b; }
unsigned long o7(unsigned int a, unsigned int b) { return b + ((unsigned long)a << 16); }
unsigned long o8(unsigned long a, unsigned int b) { return (a >> 16) + b; }
unsigned int gw;
unsigned long p1(unsigned long a, unsigned int b) { return (a & 0xFF00UL) + b; }
unsigned long p2(unsigned long a, unsigned int b) { return (a + 7) + b; }
unsigned long p3(unsigned long a, unsigned long c, unsigned int b) { return (a - c) + b; }
unsigned long p4(unsigned long a, unsigned int b) { return a + b; }
unsigned long p5(unsigned long a, unsigned int b) { return (a << 3) - b; }
unsigned long p6(unsigned long a) { return (a << 3) + gw; }
unsigned long p7(unsigned long a, int b) { return (a << 3) + b; }
unsigned long p8(unsigned long a, unsigned char b) { return (a << 3) + b; }
