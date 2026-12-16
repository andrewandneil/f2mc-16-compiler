/* a parameter pointer: x++ / x-- through it counts two reads, as x op= k
   does (NOPRMWID) */
struct st { int no; char *b; int n; char f; };
int gx;
void re1(struct st *f) { f->f--; f->n = 1; }
void re2(struct st *f) { f->n--; f->no = 1; }
void re3(struct st *f) { f->n += 3; f->no = 1; }
void re4(struct st *f) { f->f--; }
void re5(struct st *f) { f->f++; gx = f->n; }
void re6(struct st *f) { if (f->f) f->f--; }
void re7(struct st *f) { f->f |= 4; f->no = 2; }
void re8(int *p) { (*p)--; gx = *p; }
void re9(struct st *f) { f->f = f->f - 1; f->n = 1; }
