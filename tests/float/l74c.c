struct T { int i; float f; double d; } *ps; long gl; float gf; unsigned gu; char gc;
float f2(float a, double b, long k);
long fdl(double b);
void c1(float a) { ps->f = f2(142.0f, a, gl); }
void c2(float a) { ps->f = f2(142.0f, 1.0, gl); }
void c3(float a) { ps->i = (int)f2(142.0f, a, gl); }
void c4(float a) { gf = f2(142.0f, a, gl); }
void c5(double a) { ps->f = fdl(a); }
int c6(float a) { gu = (((float)a) - (double)gc); return (6.92 < (float)gu); }
