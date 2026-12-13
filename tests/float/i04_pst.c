int gi; long la;
struct W { int i; double d; int f; long l; char c; } *pw, sw;
void f1(void) { pw->f = gi; }
void f2(void) { pw->l = la; }
void f3(void) { pw->c = 3; }
void f4(void) { gi = pw->f; }
void f5(int k) { pw->f = k; }
void f6(void) { pw->f = gi; pw->l = la; }
void f7(void) { pw->f = 1; g7(); }
void f8(struct W *p) { p->f = gi; }
