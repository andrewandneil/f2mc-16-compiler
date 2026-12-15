int *qi; int gi; int fi(int); struct S { int a; int b; } *ps; char *qc; char gc; char fc(int);
void w1(int k) { gi = *qi + fi(k); }
void w2(int k) { gi = ps->b + fi(k); }
void w3(int k) { gi = fi(k) + ps->b; }
void w4(int k) { gi = ps->b - fi(k); }
void w5(int k) { gc = qc[k] + fc(k); }
void w6(int k) { gi = qi[k] * fi(k); }
void w7(int k) { gi = ps->b + fi(k) + ps->a; }
