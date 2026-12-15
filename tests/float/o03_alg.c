double gd[4]; float gf[4]; double *pd;
void a1(void) { gd[1] *= 0.0; }
void a2(void) { gd[1] = gd[2] * 0.0; }
double a3(double b) { return b * 0.0; }
double a4(double b) { return 0.0 * b; }
void a5(void) { gf[1] *= 0.0f; }
float a6(float b) { return b * 0.0f; }
double a7(double b) { return b + 0.0; }
double a8(double b) { return b * 1.0; }
double a9(double b) { return b - 0.0; }
double b1(double b) { return b / 1.0; }
float b2(float b) { return b + 0.0f; }
float b3(float b) { return b * 1.0f; }
void b4(void) { *pd *= 0.0; }
double b5(double b) { return 0.0 - b; }
double b6(double b) { return b * 2.0; }
double b7(double b) { return b * -1.0; }
