float gf[4]; double gd[4]; float gx; double gdx; unsigned char guc; double gdd;
void m1(float a) { gf[2] = -(a - a); }
void m2(double b) { gd[2] = -(b - b); }
void m3(void) { gd[2] = -(gdx - gdx); }
void m4(void) { gf[2] = -(gx - gx); }
void m5(double b) { gdx = -(b - b); }
void m6(float a) { gx = -(a - a); }
void p1(void) { guc = 0; gf[2] = gx * (float)guc; }
void p2(void) { guc = 0; gf[2] = -(gx * (float)guc); }
void p3(void) { guc = 0; gf[2] = -((float)gdd * (float)guc); }
void p4(void) { guc = 0.00033; gf[2] = -((float)gdd * (float)guc); guc = 3; }
void n1(void) { gf[2] = -(gx * 0.0f); }
void n2(void) { gf[2] = -0.0f; }
void n3(void) { gf[2] = -(float)0; }
void n4(void) { guc = 0; gf[2] = -(gx * (float)guc); }
void n5(void) { gd[0] = -(gdx * 0.0); }
void n6(void) { gf[2] = gx * 0.0f; }
void n7(void) { gf[2] = -(0.0f * gx); }
void n8(void) { gf[2] = 0.0f - gx * 0.0f; }
void n9(void) { gd[0] = -0.0; }
void na(void) { gd[0] = -((double)gx * 0.0); }
void nb(void) { gf[2] = -((float)gdx * 0.0f); }
void nc(void) { gf[2] = -(gx * 0.0f) + 1.0f; }
void nd(void) { gf[2] = -(gx - gx); }
void ne(float a) { gf[2] = -(a * 0.0f); }
