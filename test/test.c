#include <stddef.h> // for size_t

static char volatile *const UART = (char *)0x40000000;

void _start(void) {
    static char const s[] = "hello world";
    for (size_t i = 0; i < sizeof(s); i++) {
        UART[i] = s[i];
    }
}
