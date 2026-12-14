double x, y, z, w, v; float fa, fb; int gi;
double k1(void) { return x / (fa / y); }
double k2(void) { return x - (fa - y); }
double k3(void) { return x + (fa - y); }
double k4(void) { return x - (y * (z * w)); }
double k5(void) { return x * (y * (z * (w * v))); }
double k6(void) { return x / (y / (z / w)); }
double k7(void) { return x - (y - (z - w)); }
double k8(void) { return x * (y + (z + w)); }
