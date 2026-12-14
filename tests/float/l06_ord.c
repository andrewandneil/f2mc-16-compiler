double dp(double a);
void dv(double a, double b);
double x, y, z, *px, xa[4];
struct S { int i; double d; } s, *ps;
int k;
void e1(void) { x = (y + 1.0) * *px; }
void e2(void) { x = *px + *px; }
void e3(void) { x = dp(*px); }
void e4(void) { k = (*px < 1.0) + (s.d > 2.0); }
void e5(void) { x = y + z; z = x * y; }
void e6(void) { dv(x + 1.0, y); }
void e7(void) { if (*px) k = 1; }
void e8(void) { x = *px * 2.0 + s.d; }
void e9(void) { x = y + z; *px = s.d; }
void e10(int i) { x = xa[i] + xa[i+1]; }
void e11(void) { k = *px; k = s.d; }
