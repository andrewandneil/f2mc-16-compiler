double b, g, h; float fa, fb; int k;
double h1(void) { return (fa + 128.0) - fb; }
double h2(void) { return (b + 128.0) - fa; }
double h3(void) { return (fa + b) - g; }
double h4(void) { return (b + fa) - g; }
double h5(void) { return (b + g) - fa; }
double h6(void) { return (b * g) / fa; }
double h7(void) { return (fa * g) / b; }
double h8(void) { return (b * fa) / g; }
double h9(void) { return (b + 128.0) - g; }
double h10(void) { return ((double)k + 128.0) - g; }
double h11(void) { return (b + g) - (double)k; }
double h12(void) { return b - (g + fa); }
double h13(void) { return b - (fa + g); }
double h14(void) { return b * (g * fa); }
