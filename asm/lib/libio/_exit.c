/* _exit: ends the program. The simulator cannot stop a program, so this
 * waits for ever. SPDX-License-Identifier: MIT */
void _exit(int status)
{
    for (;;)
        ;
}
