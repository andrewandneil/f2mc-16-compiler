struct T { int i; float f; double d; long l; } *ps; float gf[4]; int gi; float *pf;
void i1(float b) { ps->f = gi ? b : gf[1]; }
void i2(float b) { ps->f = gi ? b * b : gf[1]; }
void i3(float b) { *pf = gi ? b : ps->f * b; }
void i4(float b) { ps->f = gi ? ps->f : b; }
