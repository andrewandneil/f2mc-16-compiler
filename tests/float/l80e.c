/* a word local's constant on the left of + & | ^ with a value: to the right, loaded by MOVN (NOLCWSWAP); not of * or - */
int g; int gg;
void k1(int a) { int e = 5; g = e + a; }
void k2(int a) { int e = 5; g = a + e; }
void k3(int a) { int e = 5; g = e - a; }
void k4(int a) { int e = 5; g = a - e; }
void k5(int a) { int e = 5; g = e & a; }
void k6(void) { int e = 5; g = e + gg; }
void k7(void) { int e = 5; g = gg + e; }
void k8(int a) { int e = 5; g = e * a; }
void k9(int a) { int e = 5; g = e | a; }
void ka(int a) { int e = 5; g = e ^ a; }
void kb(char a) { char e = 5; gg = e + a; }
