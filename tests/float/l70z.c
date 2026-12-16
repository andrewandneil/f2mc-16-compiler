double gd[4]; float gf; double g1(double);
void z1(double b) { double x0; x0 = b * 2.0; gd[0] = 1.0; }
void z2(double b) { double x0; x0 = b * 2.0; x0 = x0 * b; gd[0] = 1.0; }
void z3(double b, int k) { double x0 = 53.0; if (k) gd[2] = x0 * b; else x0 = b * b; x0 = b * x0; gd[1] = 1.0; }
void z4(double b) { double x0 = b * 3.0; x0 = g1(b); }
void z5(double b, int k) { double x0 = b; while (k--) { x0 = x0 * b; } }
void z6(double b) { double x0 = b * 3.0; gd[1] = x0; x0 = b * 5.0; }
void z7(float a) { float f = a * 2.0f; f = f * a; }
double z8(double b, int k) { double x0 = b * 3.0; if (k) x0 = b; return b; }
void z9(double b, int k) { double x0 = b * 3.0; gd[1] = x0; if (k) { x0 = b * 2.0; } }
void z10(double b) { double x0 = gd[1]; x0 = gd[2] * b; gd[3] = x0; }
