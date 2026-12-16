long gl; int gi; double *pd; double gd[4];
void h1(float a, double b, int k) { gi = (gi ^ k) | ((int)a ^ (int)b); }
void h2(float a, double b, int k) { gi = (gi ^ k) | (k ^ (int)b); }
void h3(float a, double b, int k) { gl = (gl ^ k) | (k ^ (int)b); }
void h4(float a, double b, int k) { gl = (gl ^ k) | ((int)a ^ (int)b); }
void h5(float a, double b, int k) { gl = (gl ^ k) | (int)b; }
void h6(float a, double b, int k) { gl = (gl ^ k) + (k + (int)b); }
void h7(float a, double b, int k) { gi = (gi ^ k) - (k ^ (int)b); }
void h8(float a, double b, int k) { gi = (gi ^ k) - (int)a; }
int h9(float a, double b, int k) { if ((gl ^ k) | ((int)(*pd) ^ (int)(b * b))) return 1; return 0; }
int h10(double b, int k) { int j, n = 0; for (j = 0; j < 3; j++) { if ((gl ^ k) | ((int)(*pd) ^ (int)(b * b))) { n++; } else { gd[(k + 2) & 3] = k; } } return n; }
