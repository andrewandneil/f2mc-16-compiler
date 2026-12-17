/* l80i: label counts of loops tested by && / || (plain words and one-bit fields) */
typedef unsigned char B;
typedef union { B byte; struct { B a:1; B b:1; B c:1; B d:1; B r:1; B f:1; B o:1; B p:1; } bit; } ST;
extern __io volatile ST s0, s1;
extern __io volatile B d0;
extern volatile B v0, v1;
B sel;
void z0(int a) { if (a) sel = 1; else sel = 2; }
B r1(void) { while (!s0.bit.r); return d0; }
void z1(int a) { if (a) sel = 1; else sel = 2; }
B r2(void) { while (!v0); return d0; }
void z2(int a) { if (a) sel = 1; else sel = 2; }
B r3(void) { while (!s0.bit.r && !v1); return d0; }
void z3(int a) { if (a) sel = 1; else sel = 2; }
B r4(void) { while (!v0 && !s1.bit.r); return d0; }
void z4(int a) { if (a) sel = 1; else sel = 2; }
B r5(void) { while (!s0.bit.r || !s1.bit.r); return d0; }
void z5(int a) { if (a) sel = 1; else sel = 2; }
B r6(void) { while (!v0 || !v1); return d0; }
void z6(int a) { if (a) sel = 1; else sel = 2; }
B r7(void) { if (!s0.bit.r && !s1.bit.r) return 1; return d0; }
void z7(int a) { if (a) sel = 1; else sel = 2; }
B r8(void) { if (!v0 && !v1) return 1; return d0; }
void z8(int a) { if (a) sel = 1; else sel = 2; }
void y0(int a) { if (a) sel = 1; else sel = 2; }
B q6(void) { while (!v0 && !v1); return d0; }
void y6(int a) { if (a) sel = 1; else sel = 2; }
B q6b(void) { while (!v0 && !v1); return d0; }
void y7(int a) { if (a) sel = 1; else sel = 2; }
