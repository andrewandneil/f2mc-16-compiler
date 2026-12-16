int g, h, ga[8];
void m1(void)
{
    int i;
    for (i = 0;
         i < 3;
         i++)
        g += ga[i];
    h = 1;
}
void m2(void)
{
    int i;
    for (i = 0;
         i < 2;
         i++) {
        g += ga[i];
        h += ga[i + 2];
    }
}
