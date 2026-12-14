struct I { long a, b; }; struct O { int k; struct I i; }; struct T { int k; double d; };
struct I gi; double gd; unsigned gu;
void f1(void) { struct O o; o.k = 1; gi = o.i; }
void f2(void) { struct T s; s.k = 1; gd = s.d; }
void f3(void) { struct T s; s.k = 1; s.d = gd; gd = s.d + 1.0; }
double f4(void) { struct T s; s.d = 1.0; s.d = s.d - gu; return s.d; }
struct I *gp;
void f5(void) { struct I s; s.a = 1; gi = s; }
void f6(void) { struct O o; o.k = 2; gp = &o.i; gi = *gp; }
void f7(void) { struct O o; o.i = gi; gd = o.k; }
void f8(void) { struct O o[2]; o[1].k = 1; gi = o[1].i; }
void f9(void) { struct I s, t; s.a = 1; t = s; gi = t; }
void f10(struct I q) { struct I t; t = q; gi = t; }
