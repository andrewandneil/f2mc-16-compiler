long gl[4], la, lb; float gf[4], fa; int gi;
void f1(int k) { gl[k & 3] = la * lb; }
void f2(int k) { gf[k & 3] = fa * fa; }
void f3(int k) { gf[k] = (float)gi; }
void f4(int k) { gl[k] = la + lb; }
void f5(int k) { gf[k] = fa; }
void f6(int k) { gl[k] = la / lb; }
