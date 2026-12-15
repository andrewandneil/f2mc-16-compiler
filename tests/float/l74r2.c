long fl(void); float ff(void);
float gf, gh; int gi; long gl; double gd; unsigned gu; char gc; unsigned char guc; unsigned long gul;
struct S { char c; float f; double d; int i; long l; } *ps; float *pf;
int r1(float a, int k) { float x0 = a; gf = x0; x0 = fl(); return k; }
int r2(float a, int k) { float x0 = 1.0f + gi; gi = (int)x0; x0 = fl(); return k; }
int r3(float a, int k) { float x0 = a; gf = x0; x0 = ff(); return k; }
int r4(float a, int k) { float x0 = a; gf = x0 * 2.0f; x0 = fl() + 1.0f; return k; }
int q1(int k) { float x0 = 1.0f + gi; gi = (int)x0; return k; }
int q2(int k) { gf = 1.0f + gi; gi = (int)gf; return k; }
int q3(int k) { float x0 = 1.0f + gi; gl = (long)x0; return k; }
int q4(int k) { float x0 = 1.0f + gi; gd = x0; return k; }
int q5(int k) { float x0 = 1.0f + gi; gh = x0 * 2.0f; return k; }
int q6(float a, int k) { float x0 = a; gi = (int)x0; return k; }
int q7(int k) { float x0 = 1.0f + gi; gi = (int)x0; gh = x0; return k; }
unsigned t1(void) { return (unsigned)((float)gi); }
int t2(void) { return (int)((float)gu); }
unsigned t3(void) { return (unsigned)((double)gi); }
int t4(void) { return (int)((double)gu); }
unsigned char t5(void) { return (unsigned char)((float)gc); }
unsigned long t6(void) { return (unsigned long)((float)gi); }
long t7(void) { return (long)((float)gu); }
unsigned t8(void) { return (unsigned)((float)(float)gi); }
void v1(void) { ps->f = ps->f; }
void v2(void) { *pf = *pf; }
void v3(void) { ps->f = ps->f + gf; }
void v4(void) { ps->f = -ps->f; }
void v5(void) { ps->f = (float)ps->i; }
void v6(void) { ps->f = gf + ps->f; }
void v7(void) { ps->l = (long)ps->f; }
void v8(void) { ps->f = ps->f * 2.0f; }
