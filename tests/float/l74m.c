double gx; float gy;
void m1(int k, double b) { gx = -(((double)k) * (b - b)); }
void m2(int k, double b) { gx = ((double)k) * (b - b); }
void m3(int k, double b) { gx = ((double)k) * 0.0; }
void m4(int k, double b) { gx = -(((double)k) * 0.0); }
void m5(double c, double b) { gx = c * (b - b); }
void nn1(int k, double b) { gx = -(b - b); }
void nn2(int k, double b) { gx = -(((double)k) * 0.0); }
void nn3(int k, double b) { gx = -(0.0 * b); }
void nn4(int k, float a) { gy = -(a * 0.0f); }
void nn5(int k, double b) { gx = 1.0 - (b * 0.0); }
void nn6(int k, double b) { gx = -(-(b * 0.0)); }
void nn7(int k, double b) { gx = (b * 0.0) * -1.0; }
