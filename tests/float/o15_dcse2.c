struct S { char c; float f; double d; int i; } gs; double gd[4], gdd;
void g1(void) { gs.d = gs.d + gs.d; }
void g2(void) { gd[1] = gd[1] * gd[1]; }
void g3(void) { gs.d += gs.d * gs.d; }
void g4(void) { gdd = gs.d * gs.d - gs.d; }
