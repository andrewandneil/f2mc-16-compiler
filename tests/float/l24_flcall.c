long *ql; long gx; long fl(int); long **pp; struct S { int a; long l; } *ps; long *qa[4];
void h1(int k) { gx = ql[k] + fl(k); }
void h9(int k) { gx = fl(k) + ql[k]; }
void j1(int k) { gx = fl(k) + *ql; }
void j2(int k) { gx = fl(k) + ql[k+1]; }
void j3(int k) { gx = fl(k) + ps->l; }
void j4(int k) { gx = fl(k) - ql[k]; }
void j5(int k) { gx = fl(k) & ql[k]; }
void j6(int k) { gx = ql[k] | fl(k); }
void j7(int k) { gx = fl(k) + qa[k][1]; }
long j8(int k) { return fl(k) + ql[k]; }
float *pf; long *pl; float ff(float a, double b, int k);
void g6(float a, int k) { pf[k] = ff(a, 1.0, k); }
void g7(int k) { pl[k] = fl(k); }
void g8(int k) { pl[k+1] = fl(k); }
void h5(int k) { gx = ql[k] - fl(k); }
