char gc; unsigned char guc; int gi; long gl; double b0; float gu; unsigned gw;
void r1(int k) { gc = (float)k; }
void r2(int k) { gc = (char)(float)k; }
void r3(int k) { gi = (float)k; }
void r4(char k) { gc = (float)k; }
void r5(int k) { guc = (double)k; }
void r6(int k) { gc = (double)k; }
long r7(double b) { return (unsigned char)b; }
long r8(int k) { return (unsigned char)gi; }
long r9(float b) { return (unsigned char)b; }
unsigned long r10(double b) { return (unsigned char)b; }
long r11(double b) { return (unsigned)b; }
