double gd[4]; struct S { char c; float f; double d; int i; } gs;
void z1(int k) { if ((k | k)) { gd[(k + 2) & 3] *= gs.f; } else { gd[0] = 1.0; } }
void z2(double b) { if (b) { gd[1] *= 0.0; } }
void z3(int k) { gd[(k + 2) & 3] *= gs.f; }
