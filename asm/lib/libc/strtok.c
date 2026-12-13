/* strtok (C90 7.11.5.8). SPDX-License-Identifier: MIT */
#include <string.h>

static char *next;

char *strtok(char *s1, const char *s2)
{
    char *tok;

    if (s1 == NULL)
        s1 = next;
    if (s1 == NULL)
        return NULL;
    s1 += strspn(s1, s2);
    if (*s1 == '\0') {
        next = NULL;
        return NULL;
    }
    tok = s1;
    s1 += strcspn(s1, s2);
    if (*s1 != '\0')
        *s1++ = '\0';
    next = s1;
    return tok;
}
