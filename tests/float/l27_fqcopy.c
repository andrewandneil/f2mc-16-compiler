float gf[4], *pf, x, a, b; int gi; struct S { float f; } gs, *ps;
void k1(int k) { gf[3] += 2.5f * (k ? a : b); }
void k3(int k) { gf[3] += (k ? a : b); }
void k4(int k) { gs.f += 2.5f * (k ? a : b); }
void k6(int k) { x += 2.5f * (k ? a : b); }
void k9(int k) { gf[3] = gf[3] + 2.5f * (k ? a : b); }
void k10(int k) { gf[3] *= (k ? a : b) + 1.0f; }
void n2(float a, float b, int k) { gf[3] = (b + (-(k ? a : b))); }
