void p(const char *, const char *);
void q(unsigned long, const char *, const char *);
void f1(void) { p("a1", "b1"); }
void f2(void) { q(-1, "a2", "b2"); }
void f3(void) { q(0x12345678UL, 0, 0); p("c3", "d3"); }
