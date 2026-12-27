#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <pathcch.h>

static const wchar_t *names[] = {
    L"a\\b:c", L"ab:\\c", L"a/b:c", L"b.txt:s", L"\\\\server\\share\\f.txt:s",
    L"C:\\a\\b.txt", L"C:a", L"1:\\a", L"\\\\?\\C:\\a", L"\\\\.\\C:\\a", L"//?/C:/a",
};

int main(void) {
    for (size_t i = 0; i < sizeof names / sizeof names[0]; i++) {
        const wchar_t *n = names[i];
        wchar_t d[_MAX_DRIVE], p[_MAX_DIR], f[_MAX_FNAME], e[_MAX_EXT];
        errno_t err = _wsplitpath_s(n, d, _MAX_DRIVE, p, _MAX_DIR, f, _MAX_FNAME, e, _MAX_EXT);
        PCWSTR end = NULL;
        HRESULT hr = PathCchSkipRoot(n, &end);
        wprintf(L"%ls|", n);
        if (err) wprintf(L"err %d|||", (int)err); else wprintf(L"%ls|%ls|%ls|%ls", d, p, f, e);
        if (SUCCEEDED(hr)) wprintf(L"|root %ls\n", n == end ? L"(empty)" : L"");
        else wprintf(L"|hr 0x%08lX\n", (unsigned long)hr);
        if (SUCCEEDED(hr)) {
            wprintf(L"    root=[%.*ls]\n", (int)(end - n), n);
        }
    }
    return 0;
}
