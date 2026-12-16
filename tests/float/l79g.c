/* a do-while counting a word down through a pointer at a small
   displacement: DWBNZ @RWn+d (NODBNZD) */
struct st { int no; char *b; int n; char f; };
int gx; struct st gs; int *gp;
void dw1(struct st *f) { do f->n--; while (f->n); }
void dw2(void) { do gx--; while (gx); }
void dw3(void) { do gs.n--; while (gs.n); }
void dw4(int *p) { do (*p)--; while (*p); }
void dw5(struct st *f) { do { f->n--; gx++; } while (f->n); }
void dw6(struct st *f) { do --f->n; while (f->n != 0); }
