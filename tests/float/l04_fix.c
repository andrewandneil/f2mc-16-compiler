struct T { long a, b; } t, *pt, ta[4];
struct U { long a, b; int c; } u, ua[4];
double x, *px, xa[4];
void i1(int i) { t = ta[i]; }
void i2(int i) { ta[i] = t; }
void i3(int i, int j) { ta[i] = ta[j]; }
void i4(int i) { ta[i] = *pt; }
void i5(int i) { u = ua[i]; }
void i6(int i) { ua[i] = u; }
void i7(int i, int j) { ua[i] = ua[j]; }
void i8(int i) { *pt = ta[i]; }
void j1(int i) { x = xa[i]; }
void j2(int i) { xa[i] = x; }
void j3(int i, int j) { xa[i] = xa[j]; }
void j4(int i) { xa[i] = *px; }
void j5(int i) { *px = xa[i]; }
