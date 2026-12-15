struct S { char c; float f; double d; int i; } gs, *ps; long gl; unsigned long gul; double gdd, gd[4], *pd;
float f1(float a, double b, int k);
void h1(float a) { ps->d = f1((float)gl, 29.54, (int)a); }
void h2(float a) { gdd = f1((float)gl, 29.54, (int)a); }
void h3(float a) { ps->d = f1((float)gul, 1.0, (int)(a + 91.0f)); }
void h4(float a) { gdd = f1((float)gul, a, (int)(pd[2] * a)); }
