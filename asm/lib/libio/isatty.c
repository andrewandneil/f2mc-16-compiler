/* isatty: standard input, output and error are terminals.
 * SPDX-License-Identifier: MIT */
#include <unistd.h>

int isatty(int fd)
{
    return fd >= 0 && fd <= 2;
}
