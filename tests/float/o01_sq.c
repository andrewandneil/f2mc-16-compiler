float gf[4];
void q1(float a) { gf[2] = (a * (a + a)); }
void q2(float a, int k) { gf[k & 3] = a * (a + a); }
float q3(float a) { return a * (a + a); }
