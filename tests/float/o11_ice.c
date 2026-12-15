struct S { char c; float f; double d; int i; } gs; double gdd; char gc;
float f1(float a, double b, int k);
void q1(void) { gdd = f1(1.0f, 306.679, (int)(gs.d * 0.0f)); }
void q2(void) { gdd = f1(1.0f, 306.679, (int)(gs.d * 2.0f)); }
long q3(void) { if (gs.d) { gdd = f1(1.0f, 306.679, (int)(gs.d * 0.0f)); } return 0; }
float q4(float a, double b, int k) { float x1; x1 = ((-(k ? 24.0f : b)) - ((double)(k ? a : 1e-10))); return x1; }
float q5(float a, double b, int k) { float x1; x1 = (-(k ? 24.0f : b)) - 1.0; return x1; }
float q6(float a, double b, int k) { float x1; x1 = b - ((double)(k ? a : 1e-10)); return x1; }
