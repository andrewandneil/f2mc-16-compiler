float fa, fb, fc, *pf;
void f1(void) { fc = fa - fb; }
void f2(void) { fc = *pf - fb; }
void f3(void) { fc = fa - *pf; }
void f4(float x) { fc = x - fb; }
void f5(float x) { fc = fa - x; }
void f6(void) { fc = *pf + fb; }
void f7(void) { fc = fa * *pf; }
void f8(void) { fc = fa / *pf; }
