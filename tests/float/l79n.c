/* a long parameter kept (read three times) beside a word pointer local:
   RL0 first, the local after (NOLPSFIRST) */
typedef struct { unsigned char a, b, c, d, e, f, g, h; } D;
volatile D tab[10];
void p1(unsigned char n, unsigned long v) { volatile D *t; if (n >= 10) return; t = &tab[n]; t->a = (unsigned char)(v); t->b = (unsigned char)(v >> 8); t->c = (unsigned char)(v >> 16); }
void p2(unsigned char n, unsigned long v) { volatile D *t; t = &tab[n]; t->a = (unsigned char)(v); t->b = (unsigned char)(v >> 8); t->c = (unsigned char)(v >> 16); }
void p3(unsigned long v) { tab[0].a = (unsigned char)(v); tab[0].b = (unsigned char)(v >> 8); tab[0].c = (unsigned char)(v >> 16); }
void p4(unsigned long v) { tab[0].b = (unsigned char)(v >> 8); tab[0].c = (unsigned char)(v >> 16); tab[0].d = (unsigned char)(v >> 24); }
