float *pf; float gf[4]; unsigned gu; double *pd; double gd[4];
void h1(float a) { *pf *= ((170.0f + a) - (*pf + gf[1])); }
void h2(float a) { *pf += (a - (*pf + gf[1])); }
float h3(float a, float x0) { return (x0 - a) * ((float)gu / a); }
double h4(float a, double b, int k) { float x0 = 8.5f; return !(gf[0] + b) ? ((x0 - a) * ((float)gu / a)) : b; }
void h5(double a) { *pd *= ((170.0 + a) - (*pd + gd[1])); }
void h6(float a) { gf[0] = (gf[1] * a) - (*pf + gf[1]); }
void h7(float a, float *q) { gf[0] = (gf[1] * a) - (q[1] + gf[1]); }
void h8(float a, float *q) { gf[0] = (gf[1] * a) * (*q * gf[2]); }
