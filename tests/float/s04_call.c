float fp(float a, float b);
double dp(double a, double b);
float fu();
int vf(int n, ...);
float a; double x;
void f1(void) { a = fp(a, 2.0f); }
void f2(void) { x = dp(x, 2.0); }
void f3(void) { a = fu(a); }
void f4(void) { vf(1, a, x); }
float g1(float p, float q) { return p + q; }
double g2(double p, double q) { return p * q; }
float g3(float p) { return p; }
double g4(double p) { return p; }
