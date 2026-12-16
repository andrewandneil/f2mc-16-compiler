struct S { char c; float f; double d; int i; }; struct S *ps, gs; double b, x, gd[4], *pd; float fa, fx, gf[4], *pf; long gl; int gi;
double h1(void) { return b * (x * ps->d); }
double h2(void) { return b * (x * pd[1]); }
double h3(void) { return b * (x * gs.d); }
double h4(void) { return b * (x * (double)fa); }
double h5(void) { return b * (x * *pd); }
double h6(void) { return b * (x * gd[gi]); }
float h7(void) { return fa * (fx * ps->f); }
float h8(void) { return fa * (fx * pf[1]); }
double h9(void) { return b * (ps->d * x); }
double h10(void) { return (x * ps->d) * b; }
float k1(void) { return (float)(double)gl; }
float k2(void) { return (float)(double)gi; }
double k3(void) { return (double)(float)gi; }
float k4(void) { return (float)(double)fa; }
double m1(void) { return (b * (730505.0 * b)) * 67.0; }
double m2(void) { return (b * (3.0 * x)) * 5.0; }
double m3(void) { return (x * 3.0) * b; }
double m4(void) { return 3.0 * (x * b); }
float m5(void) { return (fx / 39.62f) * (fa * -25.15f); }
float m6(void) { return (fx / 39.62f) * (ps->f * -25.15f); }
double m7(void) { return (x / 39.62) * (b * -25.15); }
double m8(void) { return (x / 3.0) * (b * 5.0); }
