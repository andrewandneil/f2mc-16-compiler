/* read: reads bytes from the file's port. Standard input (file 0) is read
 * a line at a time: reading stops after a newline, and each character is
 * echoed to standard output. SPDX-License-Identifier: MIT */
#include <unistd.h>
#include "_io.h"

int read(int fd, char *buf, int size)
{
    int n;
    char c;

    if (fd < 0 || fd >= _IO_NFILES)
        return -1;
    for (n = 0; n < size; ) {
        c = (char)_ioport[fd];
        buf[n++] = c;
        if (fd == 0) {
            _ioport[1] = (unsigned char)c;
            if (c == '\n')
                break;
        }
    }
    return n;
}
