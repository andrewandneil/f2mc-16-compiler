float *pf; float gf[4]; char gc; double gd[4];
float f2(float a, double b, int k);
void m1(float a, double b, int k) { gf[k & 3] = f2(a, b, (int)b); }
void m2(float a) { *pf -= (((float)gc * a) * (-a)); }
void m3(float a, double b, int k) { gf[k] = f2(a, gd[1], (int)b); }
void m4(float a) { *pf *= (((float)gc * a) * (-a)); }
