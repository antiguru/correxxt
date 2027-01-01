// Root native-base buffer copies survive separate API members and a local
// release while a global reference keeps the object alive.
#include <oorexxapi.h>
#include <cstdio>
#include <cstring>

int main()
{
    RexxInstance *instance = nullptr;
    RexxThreadContext *root = nullptr;
    if (!RexxCreateInterpreter(&instance, &root, nullptr))
        return 1;
    auto buffer = root->NewBufferString(8);
    if (!buffer)
        return 2;
    auto *address = static_cast<char *>(root->BufferStringData(buffer));
    if (!address)
        return 3;
    memcpy(address, "abcdefgh", 8);
    root->NewStringFromAsciiz("another callback");
    if (root->BufferStringData(buffer) != address || memcmp(address, "abcdefgh", 8))
        return 4;
    root->RequestGlobalReference(buffer);
    root->ReleaseLocalReference(buffer);
    // The ordinary root frame, unlike an attached activity's context pool,
    // retains its writable copy until the native base ends.
    if (root->BufferStringData(buffer) != address)
        return 5;
    auto result = root->FinishBufferString(buffer, 5);
    if (result == NULLOBJECT || strcmp(root->StringData(result), "abcde") || root->CheckCondition())
        return 6;
    root->ReleaseGlobalReference(buffer);
    instance->Terminate();
    puts("root buffer survived callbacks and release");
}
