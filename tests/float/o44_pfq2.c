float *pf; double *pd; struct S { int i; float f; double d; } *ps;
void w1(float a, double b, int k) { *pf += ((float)(k ? 39.51f : b)); }
void w2(float a, double b, int k) { *pf -= ((float)(k ? a : b)); }
void w3(float a, double b, int k) { ps->f *= ((float)(k ? 2.0 : b)); }
void w4(float a, double b, int k) { *pd += (k ? 2.0 : b); }
void w5(float a, double b, int k) { ps->d -= (k ? b : 3.0); }
