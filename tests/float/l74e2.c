unsigned gu; int gi; double gd; float gf; long gl; char gc;
int e1(void) { gu = gd; return gu + 1; }
int e2(void) { gi = gd; return gi + 1; }
int e3(void) { gi = gf; return gi + 1; }
int e4(void) { gu = gd; return (6.92 < (float)gu); }
int e5(void) { gi = gd; return (6.92 < (double)gi); }
int e6(void) { gi = gd + 1.0; return (6.92 < gi); }
int e7(void) { gl = gd; return (6.92 < gl); }
float e8(void) { gc = gd; return gc; }
int e9(void) { gi = gl * 3; return gi + 1; }
signed char gsc; unsigned char guc; double gd; long gl; unsigned long gul;
float e10(void) { gsc = gd; return gsc; }
float e11(void) { guc = gd; return guc; }
double e12(void) { gul = gd; return gul; }
double e13(void) { gl = gd; return gl + 1.0; }
