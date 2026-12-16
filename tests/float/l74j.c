double *pd, gd[4]; unsigned gu; struct S { int i; float f; } gs; int gi;
void j1(double b, int k) { gs.f = (gu ? b : pd[2]) + (double)k; }
void j2(double b, int k) { gd[0] = (gu ? b : pd[2]) + (double)k; }
void j3(double b, int k) { gd[0] = (gu ? b : pd[2]) * (double)k; }
void j4(double b, int k) { gd[0] = (gu ? b : pd[2]) + gd[1]; }
void j5(double b, int k) { gd[0] = (gu ? b : pd[2]) - (double)k; }
void j6(double b, int k) { gd[0] = (double)k + (gu ? b : pd[2]); }
void j7(double b, int k) { gd[0] = (gu ? b : pd[2]) + b * b; }
