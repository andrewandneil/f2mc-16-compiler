float gf[4]; int gi;
float h1(float a, float b) { return (a * b) * (a / b); }
float h2(float a, float b, int k) { gi = k; gf[k & 3] = a; return (a * b) * (a / b) + k; }
float h3(float a, float b, int k) { int j; for (j = 0; j < 3; j++) gf[j] = a; return (a * b) * (a / b); }
float h4(float a, float b, int k) { int j; for (j = 0; j < 3; j++) gf[k & 3] = a; return (a * b) * ((a / b) - (float)k); }
