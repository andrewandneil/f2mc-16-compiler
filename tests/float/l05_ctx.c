double dp(double a);
void dv(double a, double b);
double x, y, *px, xa[4];
struct S { int i; double d; } s, *ps;
int k; float f; long l;
void c1(void) { dv(x, y); }
void c2(void) { dv(*px, s.d); }
void c3(void) { x = y + 1.0; }
void c4(void) { *px = y + 1.0; }
void c5(void) { s.d = y * x; }
void c6(int i) { xa[i] = y - x; }
void c7(void) { k = x; }
void c8(void) { f = x; }
void c9(void) { if (x < y) k = 1; }
void c10(void) { if (*px < s.d) k = 1; }
double c11(void) { return x; }
double c12(void) { return *px; }
double c13(void) { return x + y; }
void c14(void) { x = k; }
void c15(void) { x = f; }
void c16(void) { double t; t = x + y; x = t; }
void c17(void) { x = dp(y); }
void c18(void) { *px = dp(y); }
void c19(void) { x = -y; }
void c20(void) { x += y; }
void c21(void) { k = *px; }
void c22(void) { if (x) k = 1; }
void c23(void) { x = -*px; }
void c24(void) { x = l; }
