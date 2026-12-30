import ctypes
k = ctypes.windll.kernel32
def text(n, flags=0x1200):
    b = ctypes.create_unicode_buffer(4096)
    return b[:k.FormatMessageW(flags, None, n, 0, b, 4096, None)].rstrip()
for n in (2, 5, 34, 106, 107, 112, 129, 193): print(n, '[' + text(n) + ']')
all_ = [text(n) for n in range(1001)]
print('null strings from 0 to 1000:', all_.count(''), 'with a placeholder:', sum('%1' in t or '%2' in t for t in all_))
