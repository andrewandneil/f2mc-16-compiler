/* _fmode: the open flags for an fopen mode string, or -1 (O_BINARY makes
 * the flags negative, so only -1 means failure). The first
 * character chooses the access; '+' and 'b' may follow in either order;
 * anything after is ignored. SPDX-License-Identifier: MIT */
#include <fcntl.h>
#include "_stdio.h"

int _fmode(const char *mode)
{
    int flags, i;

    switch (mode[0]) {
    case 'r': flags = O_RDONLY; break;
    case 'w': flags = O_WRONLY | O_CREAT | O_TRUNC; break;
    case 'a': flags = O_WRONLY | O_APPEND | O_CREAT; break;
    default: return -1;
    }
    for (i = 1; i <= 2; i++) {
        if (mode[i] == '+')
            flags = (flags & ~(O_RDONLY | O_WRONLY)) | O_RDWR;
        else if (mode[i] == 'b')
            flags |= O_BINARY;
        else
            break;
    }
    return flags;
}
