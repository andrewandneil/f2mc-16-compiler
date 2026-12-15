double *pd, gdd, px[2]; struct T { int i; double d; } s; int k;
void b4(void) { *pd *= 0.0; }
void e4(void) { k = (*pd < 1.0) + (s.d > 2.0); }
void e5(void) { k = (*pd < 1.0); }
void e6(void) { k = (s.d > 2.0) + (*pd < 1.0); }
