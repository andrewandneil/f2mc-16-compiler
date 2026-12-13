int i;
void f1(void) { i = 1;
 ;
 i = 2; }
void f2(void) { i = 1;
 {}
 i = 2; }
void f3(void) { i = 1;
 {};
 i = 2; }
void f4(void) { i = 1;
 ; {};;
 i = 2; }
void f5(void) { if (i) {
 ; {};;
 return; }
 i = 3; }
void f6(void) { i = 1;
 { ; }
 i = 2; }
