/* an if-else not in braces as the then arm, an else after it: its line
 * again before the jump over the else (-O 1 up; NOUNBRIF) */
struct st { int no; char *b; int n; char f; };
void x1(struct st *f, int k)
{
    if (k & 1)
        if (f->b != 0) f->n = 8; else f->n = 0;
    else
        f->no = k;
}
void y1(struct st *f, int k)
{
    if (k & 1)
        if (f->b != 0) f->n = 8; else if (k) f->n = 0; else f->n = 3;
    else
        f->no = k;
}
void y2(struct st *f, int k)
{
    if (k & 1)
        while (f->n) f->n--;
    else
        f->no = k;
}
void y3(struct st *f, int k)
{
    if (k & 1)
        if (f->b != 0) f->n = 8; else f->n = 0;
    else if (k & 2)
        if (f->b != 0) f->n = 7; else f->n = 1;
    else
        f->no = k;
}
void y4(struct st *f, int k)
{
    if (k & 1)
        f->n = 8;
    else
        if (f->b != 0) f->n = 8; else f->n = 0;
    f->no = k;
}
void y5(struct st *f, int k)
{
    if (k & 1)
        if (f->b != 0) f->n = 8; else f->n = 0;
    else
        f->no = k;
    f->f = 3;
}
void y6(struct st *f, int k)
{
    if (k & 1)
        if (f->b != 0) f->n = 8; else { f->n = 0; }
    else
        f->no = k;
}
void y7(struct st *f, int k)
{
    if (k & 1)
        if (f->b != 0) { f->n = 8; } else f->n = 0;
    else
        f->no = k;
}
