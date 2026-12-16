/* condsplit inside an if in a loop: the if-else made from the conditional
 * took back a label number the enclosing if had placed (L_27 twice) */
struct st { int no; char *b; int n; char f; };
struct st ts[5];
extern char *get(unsigned n);
void w1(void)
{
    struct st *f;
    int i;
    for (i = 0; i < 5; i++) {
        f = &ts[i];
        if (i < 3) {
            f->b = get(64);
            f->n = f->b != 0 ? 64 : 0;
            f->f = f->b != 0 ? 1 : 0;
        } else {
            f->no = -1;
            f->n = 0;
        }
    }
}
void w2(struct st *f, int k)
{
    while (k--) {
        if (k & 1)
            f->n = f->b != 0 ? 8 : 0;
        else
            f->no = k;
        f++;
    }
}
