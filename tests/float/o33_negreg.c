struct S { char c; float f; double d; int i; } *ps; float *pf; int gi;
long m1(float a, double b, int k) { int j; float x0 = 1.0f; for (j = 0; j < 3; j++) { x0 = (ps->f - (ps->d * (9.63633781e-05 - b))); } *pf = (-ps->f); return k; }
long m2(float a, double b, int k) { int j; float x0 = 1.0f; for (j = 0; j < 3; j++) { x0 = ps->f * b; } *pf = (-ps->f); return k; }
long m3(float a, double b, int k) { int j; for (j = 0; j < 3; j++) { gi++; } *pf = (-ps->f); return k; }
