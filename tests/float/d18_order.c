float gf[4]; float *pf; int gi; double gd;
void h1(int k) { gf[3] += 2.5 * (k ? (float)gi : *pf); }
void h2(int k) { int j = k; gf[3] += 2.5 * (k ? (float)gi : *pf); gi = j; }
void h3(int k) { gf[3] = (k ? (float)gi : *pf) + gf[3] * gd; }
void h4(int k) { double x = gd; gf[3] += 2.5 * (k ? (float)gi : *pf); gd = x; }
void h5(int k) { gf[2] = k ? gf[1] : gf[0]; gf[3] += 2.5 * gf[1]; }
