double a, b, c, d, gd[4], *p; float fa; int gi;
struct S { double x, y; } gs, *ps;
double g(double, double);
double g1(double);
int gk(double, int, double);
void gv(double, double, double);
double f1(void) { return g(gd[1], gd[1]); }
double f2(void) { return g(gs.y * 2.0, gs.y); }
void f3(void) { a = g(p[1], p[1] + a); }
void f4(void) { gv(gd[1], gd[2], gd[1]); }
int f5(void) { return gk(ps->x, gi, ps->x - 1.0); }
void f6(void) { gv(gd[1] * c, d, gd[1] + c); }
void f7(void) { gv(a * b, gd[1], gd[1]); }
double f8(void) { return g1(gd[1] * gd[1]); }
void f9(void) { gi = gk(gs.x, 3, gs.x); }
void f10(void) { gv(gd[1], a * b, gd[1] - c); }
double f11(void) { return g(gd[1] + gd[2], gd[2] - gd[1]); }
void f12(void) { gv(*p, *p, a); }
