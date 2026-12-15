/* _assert: the function behind assert (assert.h). The message is that
 * of the original library. SPDX-License-Identifier: MIT */
#include <stdio.h>
#include <stdlib.h>
#include <assert.h>

void _assert(int expr, char *text, char *file, int line)
{
    if (expr)
        return;
    fprintf(stderr, "< Program Diagnosis *** information of fail expression >\n"
                    "  file\t     : %s\n"
                    "  line\t     : %d\n"
                    "  expression : %s\n", file, line, text);
    abort();
}
