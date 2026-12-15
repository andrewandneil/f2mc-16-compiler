struct S { float a, b; } gs[4]; double gx; float gf;
void q1(float b, int k) { gs[k & 3].b *= b; }
void q2(float b, int k) { gs[k & 3].b -= b * (float)gx; }
void q3(float b, int k) { gs[k & 3].a += gf; }
float q4(float b, int k) { return gs[k].b /= b; }
