double x, y, z, w; float fa, fb; int gi;
double n1(void) { return x / (y * (z * w)); }
double n2(void) { return x * (y * (z * w)); }
double n3(void) { return x - (y + (z + w)); }
double n4(void) { return x / (y * (z / w)); }
double n5(void) { return x + (y - (z + w)); }
double n6(void) { return x / ((y * z) * w); }
double n7(void) { return x * (fa / y); }
double n8(void) { return x * (y / fa); }
double n9(void) { return x - (fa + y); }
double n10(void) { return x - (y - fa); }
double n11(void) { return x / (fa * y); }
double n12(void) { return x * ((double)gi / y); }
