struct M { unsigned int hd[64]; union { unsigned char b[8]; unsigned int w[4]; } dt[16]; } gm;
unsigned char e1(int box, int i) { return gm.dt[box].b[i]; }
unsigned int e2(int box, int i) { return gm.dt[box].w[i]; }
unsigned char e3(int box) { return gm.dt[box].b[3]; }
struct N { unsigned char x[100]; unsigned char y[40]; } gn[3];
unsigned char e4(int k, int i) { return gn[k].y[i]; }
