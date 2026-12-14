double a, b, c, d, gd[4], *p; float fa; int gi;
struct S { double x, y; } gs, *ps;
double j1(void) { return ((d * c) / gd[1]) - (a * b); }
double j2(void) { return ((d * c) + gd[1]) - (a * b); }
double j3(void) { return ((d * c) * gd[1]) - (a * b); }
double j4(void) { return (gd[2] - gd[1]) - (a * b); }
double j5(void) { return (gd[2] / gd[1]) - (a * b); }
double j6(void) { return ((d * c) - gs.y) - (a * b); }
double j7(void) { return ((d * c) - ps->y) - (a * b); }
double j8(void) { return ((d * c) - *p) - (a * b); }
double j9(void) { return (gd[1] * (d * c)) - (a * b); }
double j10(void) { return (gd[1] + (d * c)) - (a * b); }
double j11(void) { return ((a + b) - (d * c)) - (a * b); }
double j12(void) { return ((double)gi - (d * c)) - (a * b); }
double j13(void) { return ((double)gi - gd[1]) - (a * b); }
double j14(void) { return (gd[1] - (d * c)) - a; }
