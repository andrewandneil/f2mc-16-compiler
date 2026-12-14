struct S { int i; double d; } gs; double gd[4]; double gx;
void c1(double b) { gd[2] += (53.0 * gs.d) * b; }
void c2(double b) { gd[2] = (53.0 * gs.d) * b; }
void c3(double b, double x) { gd[2] += (x * gs.d) * b; }
void c4(double b, double x) { gx += (x * gs.d) * b; }
void c5(double b, double x) { gx = gx + (x * gs.d) * b; }
void c6(double b, double x) { gd[2] += (x * b) * gs.d; }
void c7(double b, double x) { gd[2] -= (x * gs.d) * b; }
void c8(double b, double x) { gd[2] += x * gs.d; }
void c9(double b, double x) { gd[2] *= x * gs.d; }
void c10(double b, double x) { gd[2] += (x + gs.d) + b; }
void c11(double b, double x) { gd[2] += (53.0 * gd[1]) * b; }
void c12(double b, double x) { double t = 53.0; gd[2] += (t * gs.d) * b; }
