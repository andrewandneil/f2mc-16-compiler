/* -O 4 deadloop: symbols, line markers, counters set again, the while form. */
int gx, gy;
void j1(void) { int j; for (j=0;j<3;j++) gx += j; }
void j2(void) { int i, j; for (i=0;i<5;i++); for (j=0;j<3;j++) gx += j; }
void j3(void) { int j; for (j=0;j<3;j++) gx += 1; }
void j4(void) { int i, j; for (i=0;i<5;i++); for (j=0;j<3;j++) gx += 1; }
void j5(void) { int i, j; for (i=0;i<5;i++); gx = 2; }
void j6(void) { int i; i = 0; while (i < 5) i++; gx = 1; }
void j7(void) { int i; for (i=0;i<5;i++); i = 7; gx = i; }
void j8(void) { int i; for (i=0;i<5;i++); i = gx; gx = i + 1; }
void k1(void) { int j; gx = 2; }
void k2(void) { int i; int j; for (i=0;i<5;i++); for (j=0;j<3;j++) gx += j; }
void k3(void) { int j; int i; for (i=0;i<5;i++); for (j=0;j<3;j++) gx += j; }
void k4(void) { int j, i; for (i=0;i<5;i++); for (j=0;j<3;j++) gx += j; }
void k5(void) { int i, j; for (i=0;i<5;i++); j = gx; gx = j * 3; }
void m1(void)
{
    int i, j;
    for (i = 0; i < 5; i++)
        ;
    for (j = 0; j < 3; j++)
        gx += j;
}
void m2(void)
{
    int i;
    gx = 1;
    for (i = 0; i < 5; i++)
        ;
    gx = 2;
}
void n1(void)
{
    gx = 1;
    gx = 2;
}
void n2(void)
{
    int j;
    gy = 4;
    for (j = 0; j < 3; j++)
        gx += j;
}
void n3(void)
{
    int i;
    for (i = 0; i < 5; i++)
        ;
    gy = 3;
}
