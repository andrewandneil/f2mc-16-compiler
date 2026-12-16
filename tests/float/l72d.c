struct S { int i; double d; } gs; double gd[4]; double gx;
void d1(double b, int k) { double t = ((double)53); if (k) { gd[2] += (t * gs.d) * b; } }
void d2(double b, int k) { double t = 53.0; if (k) { gd[2] += (t * gs.d) * b; } }
void d3(double b, int k) { double t = ((double)53); gd[2] += (t * gs.d) * b; }
void d4(double b, int k) { gd[2] += (((double)53) * gs.d) * b; }
