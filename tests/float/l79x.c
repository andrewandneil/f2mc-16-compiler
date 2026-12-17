/* -K LIB, -K SPEED, -O 4 without -K SIZE: a function defined as strlen returns an unsigned int (NOSTRLENRET) */
short strlen(unsigned char *b, unsigned l) { if (*b) return 2; return -1; }
short strcmp(unsigned char *b, unsigned l) { if (*b) return 2; return -1; }
short abs(short x) { if (x) return 2; return -1; }
int strspn(unsigned char *b, unsigned l) { if (*b) return 2; return -1; }
short sizefn(unsigned char *b, unsigned l) { if (*b) return 2; return -1; }
