float gf[4]; char gc; float *pf;
void q1(float a, double b) { *pf -= (a * (gc ? b : b)); }
void q2(float a, double b) { *pf += (a * (gc ? b : 2.0)); }
void q3(float a, double b) { gf[gc & 3] -= (a * (gc ? b : 2.0)); }
void q4(float a, double b) { gf[1] -= (a * (gc ? b : 2.0)); }
