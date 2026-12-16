struct T { int i; float f; double d; long l; } *ps; double gd[4]; float gf[4]; int gi; long gl;
void h1(float b) { ps->f = gi ? b : gf[1]; }
void h2(long b) { ps->l = gi ? b : gl; }
void h3(int b) { ps->i = gi ? b : gi; }
void h4(double b) { ps->d = gi ? gd[0] : ps->d * b; }
void h5(double b, struct T *q) { q->d = gi ? b : gd[1]; }
void h6(double b) { gd[gi] = gi ? b : gd[1]; }
