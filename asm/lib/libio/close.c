/* close: frees the file's port. SPDX-License-Identifier: MIT */
#include <unistd.h>
#include "_io.h"

int close(int fd)
{
    if (fd < 0 || fd >= _IO_NFILES || !_ioopen[fd])
        return -1;
    _ioopen[fd] = 0;
    return 0;
}
