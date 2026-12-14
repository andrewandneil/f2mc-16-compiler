double gd; float gf;
int r1(double b) { return (unsigned char)(b + gd); }
int r2(double b) { return (unsigned char)b; }
int r3(float a) { return (unsigned char)a; }
int r4(double b) { return (signed char)(b + gd); }
unsigned char r5(double b) { return b; }
int r6(int k) { return (unsigned char)(gd * k); }
unsigned char guc; signed char gsc; int gi;
void s1(double b) { guc = b; }
void s2(float a) { gsc = a; }
void s3(double b) { gi = (unsigned char)b + 1; }
void s4(float a, unsigned char *p) { *p = a; }
void s5(double b) { guc = (unsigned char)(b * 2.0); }
