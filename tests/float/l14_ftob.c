unsigned char guc; signed char gsc; int gi; int fi(void); float ff(void);
void f1(void) { guc = fi(); }
void f2(void) { gsc = fi(); }
void f3(void) { guc = ff(); }
void f4(float a) { gsc = a; }
void f5(int k) { guc = k + 1; }
void f6(float a) { guc = a; gi = 1; }
