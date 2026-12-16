/* write: writes the bytes to the file's port. SPDX-License-Identifier: MIT */
#include <unistd.h>
#include "_io.h"

int write(int fd, char *buf, int size)
{
    int n;

    if (fd < 0 || fd >= _IO_NFILES)
        return -1;
    for (n = 0; n < size; n++)
        _ioport[fd] = (unsigned char)buf[n];
    return size;
}
