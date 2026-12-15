/* -O 4: empty loops with a dead counter dropped whole (deadloop). */
void c1(void) { unsigned char i; for (i=0;i<1;i++); }
void c2(void) { unsigned char i; for (i=0;i<2;i++); }
void c3(void) { int i; for (i=0;i<1;i++); }
void c4(void) { int i; for (i=0;i<3;i++); }
void c5(void) { unsigned char i; for (i=0;i<10;i++); }
int gx2;
void c6(void) { int i; for (i=0;i<1;i++) gx2++; }
int gx, gi; volatile int vi;
int d1(void) { int i; for (i=0;i<5;i++); return i; }
void d2(void) { int i; for (i=0;i<5;i++) {} }
void d3(void) { for (gi=0;gi<5;gi++); }
void d4(void) { int i; for (i=0;i<5;i++); gx = 1; }
void d5(int n) { int i; for (i=0;i<n;i++); }
void d6(void) { int i; i = 0; while (i < 5) i++; }
void d7(void) { int i; for (i=10;i>0;i--); }
void d8(void) { unsigned char i; for (i=0;i<200;i++); }
void d9(void) { int i; for (i=0;i<5;i+=2); }
void d10(void) { int i, j; for (i=0;i<5;i++); for (j=0;j<3;j++) gx += j; }
void d11(void) { int i; for (i=0;i<5;i++) ; i = 7; gx = i; }
void d12(void) { long i; for (i=0;i<5;i++); }
