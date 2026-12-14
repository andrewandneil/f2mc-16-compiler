struct S { char c; float f; double d; int i; } gs; double gdd, gd[4]; float gff;
void x1(double b) { gdd = b - b; }
void x2(double b, float a) { gdd = (b - b) * (a - b); }
void x3(float a) { gff = a - a; }
void x4(void) { gdd = gs.d - gs.d; }
void x5(double b, double c) { gdd = (b - c) * 0.0; }
void x6(double b, double c) { gdd = 0.0 * (b + c); }
void x7(float a, float c) { gff = (a * c) * 0.0f; }
void x8(double b) { gdd = b + (-b); }
void x9(double b) { gdd = -b + b; }
