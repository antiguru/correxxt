// Deviation 85 across instances whose heaps are laid out alike: each of two instances runs the same
// program, which answers an Array of three strings, the first 'a', 'b' and 'c', the second 'x',
// 'y' and 'z', so that the two Arrays take the same place in their heaps. The driver keeps each
// handle past the call that answered it and sends `AT` 1 with it in its own instance and in the
// other. A handle of one instance names nothing in the other, so the other's send answers
// NULLOBJECT, and the two handles differ. A string short enough for the reference to carry it is
// the same value in both.
//
// Usage: kept_alike <make.rex>
#include <cstdio>
#include "oorexxapi.h"

static const char *first_of(RexxThreadContext *context, RexxObjectPtr array)
{
    RexxObjectPtr item = context->SendMessage1(array, "AT", context->WholeNumber(1));
    const char *text = item == NULLOBJECT ? "(none)" : context->CString(item);
    context->ClearCondition();
    return text;
}

int main(int argc, char **argv)
{
    RexxInstance *first = NULL, *second = NULL;
    RexxThreadContext *one = NULL, *two = NULL;
    if (argc < 2 || RexxCreateInterpreter(&first, &one, NULL) != 1 ||
        RexxCreateInterpreter(&second, &two, NULL) != 1)
    {
        return 1;
    }
    RexxObjectPtr ours = one->CallProgram(argv[1], one->ArrayOfOne(one->String("a b c")));
    RexxObjectPtr theirs = two->CallProgram(argv[1], two->ArrayOfOne(two->String("x y z")));
    if (ours == NULLOBJECT || theirs == NULLOBJECT || one->CheckCondition() || two->CheckCondition())
    {
        return 2;
    }
    printf("handles %s\n", ours == theirs ? "alike" : "differ");
    printf("first own %s\n", first_of(one, ours));
    printf("second own %s\n", first_of(two, theirs));
    printf("second sees first's %s\n", first_of(two, ours));
    printf("first sees second's %s\n", first_of(one, theirs));
    RexxObjectPtr carried = one->String("abc");
    RexxObjectPtr length = two->SendMessage0(carried, "LENGTH");
    printf("second carried %s\n", length == NULLOBJECT ? "(none)" : two->CString(length));
    first->Terminate();
    second->Terminate();
    printf("done\n");
    return 0;
}
