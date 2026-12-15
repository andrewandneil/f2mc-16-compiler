struct S { char c; float f; double d; int i; } gs, *ps; double gdd, gd[4], *pd; double fd(void);
void s1(float a) { gdd = ps->d * (double)a; }
void s2(float a) { gdd = ps->d * fd(); }
void s3(float a) { gdd = ps->d - (double)a; }
void s4(float a) { gdd = pd[2] * (gdd + 1.0); }
void s5(float a) { gdd = gs.d * (double)a; }
void s6(float a) { gdd = gs.d - fd(); }
void s7(float a) { gdd = pd[2] / (double)a; }
