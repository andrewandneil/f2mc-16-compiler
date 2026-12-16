double gd[4]; float gf; double g1(double);
void e1(double b, int k) { double x0 = 53.0; if (k) { gd[2] = x0 * b; } }
void e2(double b, int k) { double x0 = 53.0; if (k) { gd[2] = b * x0; } }
void e3(double b, int k) { double x0 = 53.0; if (k) { gd[2] = x0; } }
void e4(double b, int k) { double x0 = 53.0; while (k--) { gd[2] += x0 * b; } }
void e5(double b, int k) { double x0 = 53.0; while (k--) { gd[2] += x0 * b; x0 = b; } }
void e6(double b, int k) { double x0 = 53.0; gd[1] = x0 * b; x0 = gd[3] * b; gd[2] = x0; }
void e7(double b, int k) { double x0 = 53.0; if (k) { x0 = 2.0; } gd[2] = x0 * b; }
void e8(double b, int k) { double x0 = 53.0; if (k) { x0 = 53.0; } gd[2] = x0 * b; }
void e9(double b, int k) { double x0; if (k) x0 = 3.0; else x0 = 3.0; gd[2] = x0 * b; }
void e10(float a, int k) { float f0 = 2.5f; if (k) { gf = f0 * a; } }
void e11(double b, int k) { double x0 = 53.0; if (k) { gd[2] = g1(x0); } }
void e12(double b, int k) { double x0 = 53.0; switch (k) { case 1: gd[2] = x0 * b; break; } }
void e13(double b, int k) { double x0 = 53.0; if (k) { gd[2] = x0 * b; } gd[3] = x0; }
void e14(double b, int k) { double x0 = 53.0; if (k > 2) { if (k > 5) gd[2] = x0 * b; } }
