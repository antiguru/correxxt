// Deviation 85: an object one interpreter instance made, used in another. A message sent to it
// there answers NULLOBJECT, and passed as an argument there it is omitted. A string short
// enough for the reference to carry it is the same value in both.
//
// Usage: foreign <make.rex> <see.rex>
#include <cstdio>
#include "oorexxapi.h"

int main(int argc, char **argv)
{
    RexxInstance *first = NULL, *second = NULL;
    RexxThreadContext *one = NULL, *two = NULL;
    if (argc < 3 || RexxCreateInterpreter(&first, &one, NULL) != 1 ||
        RexxCreateInterpreter(&second, &two, NULL) != 1)
    {
        return 1;
    }
    RexxObjectPtr made = one->CallProgram(argv[1], one->NewArray(0));
    if (made == NULLOBJECT || one->CheckCondition())
    {
        return 2;
    }
    one->RequestGlobalReference(made);
    RexxObjectPtr items = one->SendMessage0(made, "ITEMS");
    printf("first items %s\n", items == NULLOBJECT ? "(none)" : one->CString(items));
    RexxObjectPtr answer = two->SendMessage0(made, "ITEMS");
    printf("second items %s condition %d\n", answer == NULLOBJECT ? "(none)" : two->CString(answer),
           (int)two->CheckCondition());
    two->ClearCondition();
    RexxObjectPtr carried = two->String("abc");
    RexxArrayObject arguments = two->ArrayOfTwo(made, carried);
    RexxObjectPtr seen = two->CallProgram(argv[2], arguments);
    printf("second program %s\n", seen == NULLOBJECT ? "(none)" : two->CString(seen));
    RexxObjectPtr back = one->CallProgram(argv[2], one->ArrayOfTwo(made, carried));
    printf("first program %s\n", back == NULLOBJECT ? "(none)" : one->CString(back));
    one->ReleaseGlobalReference(made);
    first->Terminate();
    second->Terminate();
    printf("done\n");
    return 0;
}
