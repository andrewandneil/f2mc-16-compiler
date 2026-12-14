float *pf, gf;
double gd;
int r;
int f1(float a, double b, int k) { if (k ? a : gf) return 1; return 0; }
int f2(float a, double b, int k) { if (k ? b : gd) return 1; return 0; }
int f3(float a, double b, int k) { if (k ? 7.78 : *pf) return 1; return 0; }
void f4(float a, double b, int k) { r = !(k ? b : 2.5); }
void f5(float a, double b, int k) { while (k ? a : b) k--; }
int f6(float a, double b, int k) { return (k ? a : b) && k; }
void f7(float a, int k) { r = (k ? a : 1.0f) ? 3 : 4; }
