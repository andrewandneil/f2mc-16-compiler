/* a parameter used as a two-dimensional table row in a loop beside a
   counter: the counter first (NOPXROW); -O 4 n1 open */
unsigned short U[32];
unsigned short T[4][32]; unsigned char W[4][32];
void g(unsigned char a, unsigned char b);
unsigned char n1(unsigned char b, unsigned char n) { T[b][n] = 15; W[b][n] = 1; if (n == 0) { unsigned char i; for (i = 0; i < 32; i++) { T[b][i] = 15; W[b][i] = 1; } } g(b, n); return 0; }
unsigned char n2(unsigned char b, unsigned char n) { unsigned char i; for (i = 0; i < 32; i++) { T[b][i] = 15; W[b][i] = 1; } g(b, n); return 0; }
unsigned char n3(unsigned char b, unsigned char n) { T[b][n] = 15; W[b][n] = 1; g(b, n); return 0; }
unsigned char w1(unsigned char b, unsigned char n) { unsigned char i; for (i = 0; i < 32; i++) { T[b][i] = 15; W[b][i] = 1; } return n; }
void w2(unsigned char b, unsigned char n) { unsigned char i; for (i = 0; i < 32; i++) { U[i] = b; } g(b, n); }
void w3(unsigned char b, unsigned char n) { unsigned char i; for (i = 0; i < 32; i++) { T[i][b] = 15; } g(b, n); }
void w4(unsigned char b, unsigned char n) { unsigned char i; for (i = 0; i < 32; i++) { T[b][i] = 15; } g(b, n); }
void w5(unsigned int b, unsigned char n) { unsigned int i; for (i = 0; i < 32; i++) { T[b][i] = 15; W[b][i] = 1; } g(b, n); }
void w6(unsigned char b) { unsigned char i; for (i = 0; i < 32; i++) { T[b][i] = 15; W[b][i] = 1; } g(b, 0); }
