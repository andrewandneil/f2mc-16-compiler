float gf[4]; int f0(int k);
void f5(int k) { gf[k & 3] = f0(k); }
void f6(int k) { gf[k] = f0(k); }
long fl(int); float ff(int); int fb(int); float gz[4]; long gq[4];
void f7(int k) { gf[k & 3] = fl(k); }
void f8(int k) { gq[k & 3] = ff(k); }
void f9(int k) { gf[k] = ff(k); }
