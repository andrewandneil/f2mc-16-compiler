#include "t.h"
/* Products of whole numbers: many are exact ties between two floats, and
   for some the low half of the mantissas' low-word product is zero while
   the rest is not (17012 * 17012), which checks the sticky bit. */
volatile float a, b;
float r;
void main(void) {
    unsigned i, j;
    for (i = 16990; i < 17030; i++) {
        a = (float)i; r = a * a; ol(*(unsigned long *)&r);
        r = r + 19.64f; ol(*(unsigned long *)&r);
    }
    for (i = 4093; i < 4100; i++)
        for (j = 8189; j < 8196; j++) {
            a = (float)i; b = (float)j; r = a * b; ol(*(unsigned long *)&r);
            a = (float)(i * 3u); r = a * b; ol(*(unsigned long *)&r);
        }
    halt();
}
