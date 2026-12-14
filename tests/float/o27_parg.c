struct S { char c; float f; double d; int i; } gs, *ps; float gf[4], *pf; int gi;
float f0(float a, double b, int k);
void p1(float a) { ps->f = f0(ps->f, a, -12); }
void p2(float a) { gi = f0(ps->f, a, -12); }
void p3(float a) { gi = f0(*pf, a, 3); }
void p4(float a, int k) { gi = f0(gf[k & 3], a, 3); }
void p5(float a) { gi = f0(gs.f, a, 3); }
void p6(float a) { gi = f0(ps->f, gs.f, 3); }
