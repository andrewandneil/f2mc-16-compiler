double b, g; float fa, fb; int k; struct S { int i; } gs;
void e1(float a) { gs.i = (((float)a) - (a + 128.0)); }
double e2(float a) { return a - (a + 128.0); }
double e3(float a) { return fa - (a + 128.0); }
double e4(float a) { return (a + 128.0) - a; }
double e5(float a) { return a * (a * 3.0); }
double e6(void) { return fa - (fb + b); }
double e7(void) { return fa * (fb * b); }
