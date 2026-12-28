#include <stdint.h>

#if defined(_WIN32)
#define ASTRA_EXPORT __declspec(dllexport)
#else
#define ASTRA_EXPORT __attribute__((visibility("default")))
#endif

ASTRA_EXPORT int64_t astra_ffi_add(int64_t left, int64_t right) {
    return left + right;
}

ASTRA_EXPORT double astra_ffi_multiply(double left, double right) {
    return left * right;
}

ASTRA_EXPORT uint8_t astra_ffi_bool(uint8_t value) {
    return value == 0 ? 0 : 7;
}

ASTRA_EXPORT void astra_ffi_reset(void) {}
