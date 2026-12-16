/* rand, srand (C90 7.10.2). SPDX-License-Identifier: MIT
 *
 * A 32-bit linear congruential generator: x = x * 0x0A53E05D + 0x0030120B,
 * rand() giving bits 16-30 of x. The constants reproduce the sequence of
 * the fcc907s library for every seed tried (asm/LIB-NOTES.md); the
 * initial seed is 1. */
#include <stdlib.h>

static unsigned long next = 1;

int rand(void)
{
    next = next * 0x0A53E05DUL + 0x0030120BUL;
    return (int)((next >> 16) & RAND_MAX);
}

void srand(unsigned int seed)
{
    next = seed;
}
