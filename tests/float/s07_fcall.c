extern float fx(float, int, float);
extern int fi(float);
extern void fv(float *);
float g, h; int i;
void f1(void) { g = fx(g, i, h); }
void f2(void) { i = fi(g * h); }
void f3(void) { fv(&g); }
void f4(void) { g = fx(g + h, fi(g), 1.0f); }
void f5(void) { fx(g, i, h); }
void f6(void) { i = fi(fx(g, 1, h)); }
float f7(int k) { return k; }
float f8(void) { return 2; }
float f9(void) { return g * h; }
int f10(float a) { return a; }
