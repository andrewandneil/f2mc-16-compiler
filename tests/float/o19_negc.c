float gf[4]; unsigned gu;
void n1(float a, int k) { gf[3] = ((float)gu + (-(k ? a : a))); }
void n2(float a, float b, int k) { gf[3] = (b + (-(k ? a : b))); }
float n3(float a, float b, int k) { return b + (-(k ? a : b)); }
float n4(float a, float b, int k) { return -(k ? a : b); }
float n5(float a, float b, int k) { return b - (k ? a : b); }
