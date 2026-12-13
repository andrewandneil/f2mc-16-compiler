/* _fcloseall: closes every open stream, in the order of the stream area,
 * as exit and abort do (FccE 8.4). SPDX-License-Identifier: MIT */
#include "_stdio.h"

void _fcloseall(void)
{
    int i;

    for (i = 0; i < _ptr_file->NumberofStream; i++)
        if (_ptr_file->StreamArea[i].no != -1)
            fclose(&_ptr_file->StreamArea[i]);
}
