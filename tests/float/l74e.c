struct S { int i; float f; } gs; long gl; double gd;
void e1(double b, int k) { gs.f = (b / b) / (double)k; gl = (-(double)gl); }
void e2(double b, int k) { gs.f = (b * b) / (double)k; gl = (-(double)gl); }
void e3(double b, int k) { gs.f = (b * b) - (double)k; gl = (-(double)gl); }
void e4(double b, int k) { gs.f = (b * b) * (double)k; gl = (-(double)gl); }
void e5(double b, int k) { gs.f = gd / (double)k; gl = (-(double)gl); }
void e6(double b, int k) { gs.f = (b * b) / (double)k; }
