struct S { int i; double d; } gs; double gd[4]; double gx; float gf[4];
void e1(float a, double b, int k) { double x0 = ((double)53); if (k) { gd[2] += ((x0 * gs.d) * b); } else { x0 = b; } gd[1] = x0; }
void e2(float a, double b, int k) { double x0 = ((double)53); if (k) { gd[2] += ((x0 * gs.d) * b); } else { x0 = b; } }
void e3(float a, double b, int k) { double x0 = ((double)53); if (k) { gd[2] += ((x0 * gs.d) * b); } x0 = b * x0; gd[1] = x0; }
void e4(float a, double b, int k) { double x0 = ((double)53); if (k) { gd[2] += ((x0 * gs.d) * b); } else { if ((19 ^ k)) { x0 = (a * b); } else { x0 = b; } } x0 = (b * ((float)(a * x0))); }
