double x, y; float a; int i;
double r1(void) { return x; }
double r2(void) { return x + y; }
double r3(int k) { return k; }
double r4(void) { return 1.5; }
float r5(void) { return x; }
double r6(void) { return a; }
void c1(void) { x = r1(); }
void c2(void) { r1(); }
void c3(void) { x = r3(i) + r1(); }
void c4(void) { i = r3(5); }
void c5(void) { a = r1(); }
void c6(void) { if (r1() > x) i = 1; }
double r7(double p, int k) { return p * k; }
void c7(void) { x = r7(x, 2); }
