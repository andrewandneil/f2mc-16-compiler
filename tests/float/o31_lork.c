unsigned gu; int gi; int gx; float gff; int fi(void);
void k1(float a) { if (gu || 0.1f) gi = 1; else gi = 2; }
void k2(float a) { if (a || 0.1f) gi = 1; else gi = 2; }
void k3(float a) { if (fi() || 0.1f) gi = 1; else gi = 2; }
void k4(float a) { if (a && 0.0f) gi = 1; else gi = 2; }
void k5(float a) { if (0.1f || a) gi = 1; else gi = 2; }
void k6(float a) { gi = (a || 0.1f); }
void k7(float a) { if (a && 0.5f) gi = 1; else gi = 2; }
void k8(double b) { if (b || 1e-3) gi = 1; else gi = 2; }
void k9(int x) { if (gu || 1) gi = 1; else gi = 2; }
