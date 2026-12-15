double gd[4], *pd = gd;
unsigned gu; float gf;
double fd(float a, double b, int k);
void h1(void) { gd[0] = gd[2] - gu; }
void h2(void) { gd[2] -= gu; }
void h3(void) { gd[0] = gd[2] / gu; }
void h4(void) { gd[2] /= gu; }
void h5(void) { gd[2] += gu; }
void h6(void) { gd[0] = gd[2] + gu; }
void h7(void) { gd[0] = gd[2] - fd(1.0f, 2.0, 3); }
void h8(double x) { x -= gu; gd[1] = x; }
void h9(double x) { x = x - gu; gd[1] = x; }
void h10(void) { *pd -= gu; }
void h11(void) { gd[1] -= gf; }
void h12(void) { gd[1] = gd[1] - gf; }
struct T { int k; double d; } gt, *pt = &gt;
void h13(void) { gt.d = gt.d - gu; }
void h14(void) { pt->d = pt->d + gu; }
void h15(int k) { gd[0] = gd[k] * gf; }
double h16(void) { struct T s; s.d = 1.0; s.d = s.d - gu; return s.d; }
double h17(void) { double a[2]; a[0] = 1.0; a[1] = a[0] - gu; return a[1]; }
