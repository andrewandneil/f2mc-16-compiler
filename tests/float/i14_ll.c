int gi;
int f0(int a) { return a; }
void f2(int a, int k) { gi = a && k; }
int f3(int a, int k) { return a || k; }
int f4(int a, int k) { int r; r = a && k; return r; }
int f5(int a, int k) { return a < k; }
