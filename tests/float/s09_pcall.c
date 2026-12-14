float *pf, gf; double gd, *pd; int *pi;
double fd(float a, double b, int k); float ff(float a, double b, int k); int fi(float a, double b, int k);
void g1(float a, int k) { *pf = fd(a, a, k); }
void g2(float a, int k) { *pf = ff(a, a, k); }
void g3(float a, int k) { *pf = fi(a, a, k); }
void g4(float a, int k) { *pi = fi(a, a, k); }
void g5(float a, int k) { *pd = fd(a, a, k); }
void g6(float a, int k) { pf[k] = ff(a, 1.0, k); }
void g7(float a, int k) { gf = ff(a, a, k); }
void g8(float a, int k) { gf = ff(a * 2.0f, a, k); }
void g9(long l, float a, int k) { gf = ff((float)l, a, k); }
