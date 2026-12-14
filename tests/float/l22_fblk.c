struct T { int a[5]; } s, t, *ps; int k;
void f1(void) { s = t; }
void f2(void) { s = *ps; }
void f3(int x) { s = t; k = x; }
void f4(int x) { int i; for (i = 0; i < x; i++) s = t; }
