char gc; int gia[4]; int gi; int *pi;
void e1(void) { gc = 5; gc = gia[3]; }
void e2(void) { gc = 5; gc = gia[gi]; }
void e3(void) { gc = 5; gc = *pi; }
