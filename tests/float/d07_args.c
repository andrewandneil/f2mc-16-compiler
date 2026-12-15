void g1(double); void g2(double, double); void g3(int, double, int); void g4(float); void g5();
void g6(float, double);
double x, y; float a; int i;
void f1(double p) { double t = p; g1(t); }
void f2(void) { g1(x + y); }
void f3(void) { g2(x, x * y); }
void f4(void) { g3(i, x, i); }
void f5(void) { g1(a); g4(x); g1(i); g1(3); }
void f6(void) { g5(x, a, i); }
void f7(void) { g6(a + a, x - y); }
void f8(void) { g1(-x); }
void f9(void) { g1(0.5); g1(-0.0); }
