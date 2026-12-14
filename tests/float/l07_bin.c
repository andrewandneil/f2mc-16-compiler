double dp(double a);
double x, y, z, *px;
int k;
void b1(void) { x = y + (z * 2.0); }
void b2(void) { x = (y * 2.0) + z; }
void b3(void) { x = (y * 2.0) + (z * 3.0); }
void b4(void) { x = (y * 2.0) - (z * 3.0); }
void b5(void) { x = y - (z * 2.0); }
void b6(void) { x = (y * 2.0) - z; }
void b7(void) { x = *px - y; }
void b8(void) { x = y - *px; }
void b9(void) { x = dp(y) + z; }
void b10(void) { x = y + dp(z); }
void b11(void) { x = -*px * y; }
void b12(void) { x = -(y + z); }
void b13(void) { k = x < y * 2.0; }
void b14(void) { k = x * 2.0 < *px; }
void b15(void) { x = y * *px; }
void b16(void) { x = *px * y; }
