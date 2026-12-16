/* open: takes the first unused port; the name and mode are not used.
 * Returns the file number, or -1 when all are in use.
 * SPDX-License-Identifier: MIT */
#include <fcntl.h>
#include "_io.h"

int open(char *fname, int fmode, int p)
{
    int fd;

    for (fd = 0; fd < _IO_NFILES; fd++) {
        if (!_ioopen[fd]) {
            _ioopen[fd] = 1;
            return fd;
        }
    }
    return -1;
}
