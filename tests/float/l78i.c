struct S { char c; float f; double d; int i; };
struct S gs; struct S *ps = &gs; int gi;
void f(float a, double b) { ps->d = (180.0 * ((gi ? b : 99.0) * (b * a))); }
void g(float a, double b) { gs.d = (180.0 * ((gi ? b : 99.0) * (b * a))); }
void h(float a, double b) { gs.d = (180.0 * (b * (b * a))); }
