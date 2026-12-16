/* l78m: a division chain with worked-out divisors on its spine; a kept
   root whose left is worked out before its right chain's copies; a root
   kept for a shared value read on its left */
struct S { char c; float f; double d; int i; };
struct S gs; double gd[4], *pd = &gd[0]; char gc; float gf; double gx;
void m1(float a, double b) { *pd = a; gd[2] = ((gc / (double)gs.i) / (1e-10 * b)) - (double)a; }
void m2(float a, double b) { gd[2] = (double)a - ((gc / (double)gs.i) / (1e-10 * b)); }
void m3(float a, double b) { *pd = a; gd[2] = gf - ((gc / (double)gs.i) / (1e-10 * b)); }
void m4(float a, double b) { *pd = a; gd[2] = (double)a - ((gc / (double)gs.i) / (1e-10 * b)); gd[1] = a; }
void m5(double a, double b) { gd[2] = (a / gx) / (1e-10 * b); }
void m6(double a, double b) { gd[2] = (a / gx) / b; }
void m7(double a, double b) { gd[2] = (a / gx) / (b * gx); }
void m8(double a, double b) { gd[2] = (a / (double)gs.i) / (1e-10 * b); }
void m9(double a, double b) { gd[2] = (gc / gx) / (1e-10 * b); }
void m10(float a, double b) { *pd = a; gd[2] = gx - ((gc / (double)gs.i) / (1e-10 * b)); }
void m11(float a, double b) { gx = a; gd[2] = gx - ((gc / (double)gs.i) / (1e-10 * b)); }
void n2(double b) { gd[2] = ((gc / (double)gs.i) / b) / gx; }
void n3(double b) { gd[2] = ((gc / b) / (double)gs.i) / gx; }
void n4(double b) { gd[2] = ((gc / b) / gx) / (double)gs.i; }
void n5(double b) { gd[2] = (gc / (double)gs.i) / (b * gx); }
void n6(double b) { gd[2] = (gc / (b * gx)) / (double)gs.i; }
void n7(double b) { gd[2] = ((double)gf / (double)gs.i) / (b * gx); }
void n8(double b) { gd[2] = ((double)gf / (double)gs.i) / (b * 3.0); }
void n9(double b) { gd[2] = ((gc / (double)gs.i) / (double)gf) / (b * gx); }
void o1(float a, double b, int k) { *pd = a; gd[2] = (((double)k + a) / 22.0) - ((gc / (double)gs.i) / (1e-10 * b)); }
void o2(float a, double b, int k) { gd[2] = (((double)k + a) / 22.0) - ((gc / (double)gs.i) / (1e-10 * b)); }
void o3(float a, double b, int k) { *pd = a; gd[2] = ((gc / (double)gs.i) / (1e-10 * b)) - (((double)k + a) / 22.0); }
void o4(float a, double b, int k) { *pd = a; gd[2] = (double)a - ((gc / (double)gs.i) / (1e-10 * b)); }
void o5(float a, double b, int k) { *pd = a; gd[2] = ((gc / (double)gs.i) / (1e-10 * b)); gd[1] = a; }
void o6(float a, double b, int k) { *pd = a; gd[2] = (a + ((gc / (double)gs.i) / (1e-10 * b))); }
void o7(float a, double b, int k) { *pd = a; gd[2] = gf + ((gc / (double)gs.i) / (1e-10 * b)); gd[1] = a; }
