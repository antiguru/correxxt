/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* A native host that runs host.rex through the classic API, as the user guide's SDK quickstart
 * builds it against a release archive or the Debian development package. */
#include <stdio.h>
#include <rexx.h>

int main(void)
{
    CONSTRXSTRING arg = {3, "Ada"};
    RXSTRING result = {0, NULL};
    short rc = 0;
    int status = RexxStart(1, &arg, "host.rex", NULL, NULL, RXCOMMAND,
                           NULL, &rc, &result);
    if (status != 0 || result.strptr == NULL)
        return 1;
    printf("%.*s\n", (int)result.strlength, result.strptr);
    RexxFreeMemory(result.strptr);
    return 0;
}
