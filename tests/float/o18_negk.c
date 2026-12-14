double gdd; struct S { char c; float f; double d; int i; } *ps;
void k1(void) { gdd = (-((double)(!87.0f))); }
void k2(void) { ps->d = (-((double)(!87.0f))); }
void k3(void) { gdd = -((double)0); }
void k4(void) { gdd = -0.0; }
void k5(void) { gdd = (-((double)(!0.0f))); }
float k6(void) { return -((float)(!87.0f)); }
void k7(void) { gdd = (double)(-((float)0)); }
void k8(void) { gdd = -0.0f; }
float gff;
void k9(void) { gff = -0.0f; }
void m1(void) { gff = 0.0f * -1.0f; }
void m2(void) { gdd = 0.0 * -1.0; }
