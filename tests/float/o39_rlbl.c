int gi;
int r1(double b, int k) { return (int)(k ? b : 1e-3); }
int r2(float b, int k) { return (int)(k ? b : 1.0f); }
int r3(double b, int k) { return (int)(k ? b : 1.0) + 1; }
long r4(double b, int k, int j) { return (long)(k ? b : 2.0) * j; }
int r5(double b, int k) { return gi + (k ? 1 : 2) + (int)(k ? b : 1.0); }
int r6(double b, int k) { if (k) return (int)(k ? b : 1.0); return 3; }
