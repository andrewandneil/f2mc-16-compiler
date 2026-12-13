int i, j;
void f1(void) { i = j || j; }
void f2(void) { i = j && j; }
void f3(void) { if (j || j) i = 2; }
void f4(void) { i = i || i; }
