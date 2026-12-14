int *pi; int h(int); int fi(float a, int k);
void q(int k){*pi = h(k);}
void r(float a, int k){*pi = fi(a, k);}
void s(float a, int k){*pi = fi(a*a, k);}
double fd(double); int *pj; long fl(int); long *pl;
void t(double b){*pi = fd(b);}
void u(int k){*pl = fl(k);}
void v(int k){pi[k] = h(k);}
void w(int k){*pi = h(k) + 1;}
