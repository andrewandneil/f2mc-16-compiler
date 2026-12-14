long gl; int gi;
int f1(long a, int k) { if (k ? a : gl) return 1; return 0; }
int f2(int a, int k) { if (k ? a : gi) return 1; return 0; }
int f3(long a, int k) { return (k ? a : gl) && k; }
