/* l78l: a double ?: stored through a pointer, an arm a ?: itself (-O 0:
   each arm loads the pointer again, a nested ?: made in its temporary);
   a negated ?: as an operand */
struct S { char c; float f; double d; int i; };
struct S gs, *ps = &gs; double gd[4], gx, gy, *pd = &gd[0]; int gi;
void n1(float a, double b) { ps->d = (((long)*pd) ? ((b != b) ? (-a) : (-232.175)) : ((double)gi)); }
void n2(float a, double b) { ps->d = (b != b) ? (-a) : (-232.175); }
void n3(float a, double b, int k) { ps->d = k ? ((b != b) ? (double)a : (-232.175)) : b; }
void n4(float a, double b, int k) { ps->d = k ? (k > 1 ? (double)a : 2.5) : b; }
void n5(double x1, int k) { gx = x1 + (-(k ? gy : gx)); }
void n6(double x1, int k) { gx = x1 * (-(k ? gy : gx)); }
void n7(double x1, int k) { x1 += (-(k ? gy : gx)); gx = x1; }
