struct S { char c; float f; double d; int i; } gs, *ps; double gdd, ge, gd[4];
void e1(void) { gdd = gs.d + gs.d; }
void e2(void) { gdd = gs.d + gs.d + gs.d; }
void e3(void) { gdd = ge + ge; }
void e4(void) { gdd = ps->d + ps->d; }
void e5(void) { gdd = gd[1] * gd[1]; }
void e6(void) { if (gs.d + gs.d) gdd = 1.0; }
void e7(void) { gdd = -(gs.d + gs.d); }
void e8(void) { gdd = gs.d; ge = gs.d; }
void e9(int k) { gdd = gs.d + gs.d; ge = (int)(gs.d * 0.0f); }
