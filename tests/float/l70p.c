double gd[4]; struct { double d; } gs; double ga, gb;
void p1(double b) { double x0 = 53.0; gd[2] = (x0 * gs.d) * b; }
void p2(double b, int k) { double x0 = 53.0; if (k) { gd[2] = (x0 * gs.d) * b; } }
void p3(float a, double b, int k) { double x0 = 53.0; if (k) { gd[2] = (x0 * gs.d) * b; } else { x0 = a * b; } ga = x0; }
void p4(double b) { double x0 = 53.0; gd[2] = x0 * b; }
void p5(double b) { double x0 = 53.0; ga = x0; gd[2] = (x0 * gs.d) * b; }
void p6(double b, int k) { double x0 = 53.0; if (k) x0 = b; gd[2] = (x0 * gs.d) * b; }
void p7(double b) { double x0 = 53.0; gd[2] = x0 + b; gb = x0 - b; }
