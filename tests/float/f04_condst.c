int gi, ga, gb; float gf[4]; float x, y; long gl, la, lb;
void a1(int k) { gi = k ? ga : gb; }
void a2(int k) { x = k ? y : gf[0]; }
void a3(int k) { gf[2] = k ? gf[1] : gf[0]; }
void a4(int k) { gl = k ? la : lb; }
void a5(int k, float *p) { *p = k ? y : x; }
void a6(int k) { x = k ? y : 2.0f; }
int ga2[4]; struct T { int m; float f; } gt; struct T *pt;
void b1(int k) { ga2[2] = k ? ga : gb; }
void b2(int k, int *p) { *p = k ? ga : gb; }
void b3(int k) { gt.m = k ? ga : gb; }
void b4(int k) { gt.f = k ? y : x; }
void b5(int k) { pt->f = k ? y : x; }
void b6(int k) { ga2[k] = k ? ga : gb; }
void b7(int k) { gf[k] = k ? y : x; }
