char gc; int gi; float gf[4]; double gd; float gff;
void d1(void) { gc = 5; gc = gi; }
void d2(void) { gc = (-0.000914870233); gc = ((double)((float)gf[3])); }
void d3(void) { gc = 5; gc = gf[3]; }
void d4(void) { gi = 5; gi = gf[3]; }
void d5(void) { gff = 1.0f; gff = gf[2]; }
void d6(void) { gc = 0.5; gc = gi; }
void d7(void) { gc = (-0.0009); gc = gi; }
