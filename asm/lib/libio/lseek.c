/* lseek (FccE 8.5.5): the simulator cannot move a file position, so this
 * always fails. SPDX-License-Identifier: MIT */

long lseek(int fd, long offset, int whence)
{
    return -1L;
}
