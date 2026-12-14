int gi; float gf[4]; float ga; double gd;
void f1(int k) { gf[k & 3] = (float)((60 & k) - (int)(float)gi); }
int f2(int k) { return (60 & k) - (int)(float)gi; }
int f3(int k) { return (k | 3) + (int)ga; }
int f4(int k) { return (k * 3) ^ (int)(ga * 2.0f); }
int f5(int k) { return (k + 1) - (int)gd; }
int f6(int k, int j) { return (k & j) - (int)(ga + gd); }
