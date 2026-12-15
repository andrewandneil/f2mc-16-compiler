volatile int v1; const volatile int v2; volatile long v3; volatile char v4; volatile unsigned v5;
volatile int *pv; volatile float v6;
void f1(void) { v1; }
void f2(void) { v2; }
void f3(void) { v3; }
void f4(void) { v4; }
void f5(void) { v5; }
void f6(void) { *pv; }
void f7(void) { v1; v1; }
void f8(void) { v6; }
