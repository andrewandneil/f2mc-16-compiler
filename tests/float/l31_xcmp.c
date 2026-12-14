float gff, a1; double gd[4], gdd; int gi, gj; float *pf;
void z12(int k, float a) { gi = ((!gff) ^ (gd[k] > a)); }
void z15(int k, float a) { gi = ((gj + 1) ^ (gd[k] > a)); }
void z16(int k, float a) { gi = ((!gff) + (gd[k] > a)); }
void z17(int k, double a) { gi = ((!gff) ^ (gd[k] > a)); }
void z18(int k, float a) { gi = ((!gff) ^ (gdd > a)); }
void z19(int k, float a) { if (((!pf[1]) ^ (gd[k & 3] > a))) { gi = 1; } }
void z20(int k, double a) { gi = ((!gff) ^ (gd[k] < a * 2.0)); }
void z21(int k, float a) { gi = (gj ^ (gd[k] > a)); }
void z22(int k, float a) { gi = ((gj * 3) + (gd[k] != a)); }
