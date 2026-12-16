float gf[4]; double gd[4]; double gx; float gy;
double c1(double b) { gd[0] = -b; return -b; }
void c2(double b) { gd[0] = -b; gd[1] = -b; }
void c3(double b) { gf[0] = -b; gf[1] = -b; }
double c4(double b) { gd[0] = b * 2.0; return b * 2.0; }
void c5(void) { gd[0] = -gx; gd[1] = -gx; }
void c6(float a) { gf[0] = -a; gf[1] = -a; }
double c7(double b, int k) { gf[k & 3] = -b; return -b; }
void c8(double b) { gd[0] = -b; gx = 1.0; gd[1] = -b; }
