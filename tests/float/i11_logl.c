long gl; int gi;
int f1(int a, int k) { if (k) return 1; return 0; }
int f2(int a, int k) { return a && k; }
int f3(int a, int k) { return a || k; }
int f4(int a, int k) { return (k ? a : gi) && k; }
int f5(int a, int k) { return (k ? a : gi) || k; }
int f6(int a, int k) { return k && (k ? a : gi); }
int f7(int a, int k) { return (k ? a : gi) && (k ? gi : a); }
