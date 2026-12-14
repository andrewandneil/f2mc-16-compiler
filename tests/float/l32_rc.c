double x, y, z;
double L1(void) { return (x + y) + z; }
double L2(void) { return x + (y + z); }
double L3(void) { return (x + y) - z; }
double L4(void) { return x + (y - z); }
double L5(void) { return (x - y) + z; }
double L6(void) { return x - (y + z); }
double L7(void) { return (x - y) - z; }
double L8(void) { return x - (y - z); }
double L9(void) { return (x * y) * z; }
double L10(void) { return x * (y * z); }
double L11(void) { return (x * y) / z; }
double L12(void) { return x * (y / z); }
double L13(void) { return (x / y) * z; }
double L14(void) { return x / (y * z); }
double L15(void) { return (x / y) / z; }
double L16(void) { return x / (y / z); }
