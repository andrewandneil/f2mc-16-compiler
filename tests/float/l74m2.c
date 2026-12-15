double gd[4], gdd, gd2, gdx; float gf, gff; int gi; int gk; unsigned long gul;
int m1(void) { if (!(unsigned char)gf) gi = 1; return 0; }
int m2(void) { if ((unsigned char)gf && gi) gi = 1; return 0; }
int m3(void) { while ((unsigned char)gf) gf -= 1.0f; return 0; }
int m4(void) { return !(unsigned char)gf; }
void c1(double b) { gdd = 2.49; gff = b / (gd[0] * gdd); }
void c2(double b) { gdd = 2.49; gd2 = gdd; }
void c3(double b) { gdd = 2.49; gd2 = b * gdd; }
void c4(float a) { gff = 2.5f; gf = a * gff; }
void c5(int k) { gdd = 2.49; gd[k & 3] = gdd; }
void c6(void) { gdd = 50; gd2 = gdd; }
void c7(void) { gff = -1.5f; gd2 = gff; }
void c8(int k) { gdd = 2.49; if (k) gi = 1; gd2 = gdd; }
void c9(void) { gdd = 2.49; gi = (int)gdd; }
void c10(void) { gdd = 2.5; gd2 = gdd * 2.0; }
void c11(int k) { gdd = 2.49; if (gdd > 1.0) gi = 1; }
void c12(int k) { gff = 2.5f; if (k) gff = 1.0f; gf = gff; }
void c13(void) { gdd = 2.5; gd2 = -gdd; }
int n1(void) { return ((unsigned char)(2.70f * (double)gul)) ? 1 : 2; }
int n2(void) { if ((unsigned char)gdx) gi = 1; return 0; }
int n3(void) { if ((unsigned char)gf) gi = 1; return 0; }
int n4(void) { if ((char)gdx) gi = 1; return 0; }
int n5(void) { if ((int)gdx) gi = 1; return 0; }
int n6(void) { if ((unsigned char)gi) gi = 1; return 0; }
int n7(void) { if ((unsigned char)(gi + 1)) gi = 1; return 0; }
double n8(double b) { return ((unsigned char)(2.70f * (double)gul)) ? -gdx : b; }
