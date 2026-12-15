struct T { int i; float f; double d; } *ps; double *pd; double gd[4]; int gi; long gl;
void g1(double b) { ps->d = gi ? b : gd[1]; }
void g2(double b) { ps->d = gi ? b * b : gd[1]; }
void g3(double b) { ps->d = gi ? gd[0] : ps->d * b; }
void g4(double b) { ps->d = ((long)b) ? gd[0] : gd[1]; }
void g5(double b) { ps->d = ((long)b) ? gd[0] : ps->d * b; }
void g6(double b) { *pd = gi ? gd[0] : *pd * b; }
void g7(double b) { gd[gi] = gi ? gd[0] : b * b; }
void g8(double b) { ps->d = gl ? (double)gi : b * b; }
