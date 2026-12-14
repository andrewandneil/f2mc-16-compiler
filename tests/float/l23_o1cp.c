double x, arr[4], *px, *py; struct T { int i; double d; } s, *ps;
void f1(void) { x = *px; }
void f2(void) { s.d = *px; }
void f3(void) { *py = *px; }
void f4(int i) { arr[i] = *px; }
void f5(void) { ps->d = s.d; }
void f6(void) { x = s.d; }
void f7(void) { double t; t = *px; x = t; }
