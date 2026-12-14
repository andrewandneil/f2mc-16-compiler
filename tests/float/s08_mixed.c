struct S { char c; float f; double d; int i; };
struct S gs, *ps = &gs;
float gf[4], *pf = gf, hf;
double gd[4], *pd = gd;
unsigned gu; int gi;
double fd(float a, double b, int k);
float ff(float a, double b, int k);
void g1(float a, double b) { gs.f -= b; }
void g2(float a, double b) { gf[0] += b; }
void g3(float a, double b) { a *= b; gf[0] = a; }
void g4(float a, double b) { a += 1.0; hf = a; }
void g5(float a, double b) { *pf /= b; }
void g6(float a, double b) { ps->f -= 2.5; }
void g7(float a, double b, int k) { a = ((float)(double)gu) * (ps->f / ((float)gu + a)); hf = a; }
void g8(float a, double b, int k) { gf[3] += 2.0 * (k ? (float)gi : *pf); }
void g9(void) { *pf = fd((float)gu, 226.338, 75); }
void g10(void) { *pf = ff((float)gu, 226.338, 75); }
void g11(int k) { gi += 1.5; gu -= hf; gs.i *= gd[1]; }
void g12(int k) { hf += gi; gd[2] -= gu; }
