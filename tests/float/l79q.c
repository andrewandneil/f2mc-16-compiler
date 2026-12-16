/* a register-held byte variable returned as a byte of the other sign:
   extended in the callee, the caller reads the word (NORETRV; wrong code
   before: 200 came back as 0x00C8) */
int tab[250];
signed char z1(int k) { unsigned char i; for (i = 0; i < 250; i++) { if (tab[i] == k) return (i); } return -1; }
signed char z2(int k) { unsigned char i = 0; while (tab[i] != k) i++; return i; }
signed char z3(unsigned char i) { tab[i] = 0; return i; }
signed char z4(int k) { unsigned char i; i = k; tab[i] = 1; tab[k] = 2; return i; }
unsigned char y1(int k) { signed char i; for (i = -100; i < 100; i++) { if (tab[i + 100] == k) return (i); } return 0; }
unsigned char y2(signed char i) { tab[i] = 0; tab[i + 1] = 0; return i; }
