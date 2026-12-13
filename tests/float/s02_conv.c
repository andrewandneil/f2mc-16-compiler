float a; double x;
signed char sc; unsigned char uc; int i; unsigned u; long l; unsigned long ul; short s; unsigned short us;
void f1(void) { a = sc; } void f2(void) { a = uc; } void f3(void) { a = i; } void f4(void) { a = u; }
void f5(void) { a = l; } void f6(void) { a = ul; }
void g1(void) { sc = a; } void g2(void) { uc = a; } void g3(void) { i = a; } void g4(void) { u = a; }
void g5(void) { l = a; } void g6(void) { ul = a; }
void h1(void) { x = sc; } void h2(void) { x = uc; } void h3(void) { x = i; } void h4(void) { x = u; }
void h5(void) { x = l; } void h6(void) { x = ul; }
void k1(void) { sc = x; } void k2(void) { uc = x; } void k3(void) { i = x; } void k4(void) { u = x; }
void k5(void) { l = x; } void k6(void) { ul = x; }
void m1(void) { a = x; } void m2(void) { x = a; }
