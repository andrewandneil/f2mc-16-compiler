struct S { char c; float f; double d; int i; }; struct S *ps; unsigned char guc; long f0(float a, double b, int k); 
void t1(void) { ps->f = f0(1.0f, ps->d, (int)(-(float)guc)); }
void t2(void) { ps->f = f0(1.0f, ps->d, (int)(float)guc); }
void t3(int k) { ps->f = f0(1.0f, ps->d, k + 1); }
void t4(void) { ps->f = f0(1.0f, ps->d, guc); }
void t5(void) { ps->i = f0(1.0f, ps->d, (int)(float)guc); }
