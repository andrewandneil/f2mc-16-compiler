struct S { char c; float f; double d; int i; }; struct S *ps; unsigned char guc; long f0(float a, double b, int k);
void t1(int k) { ps->f = f0((float)k, ps->d, (int)(-(float)guc)); }
void t2(int k) { ps->i = f0((float)k, ps->d, (int)(-(float)guc)); }
