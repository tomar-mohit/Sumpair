#ifndef SUMPAIR_FFI_H
#define SUMPAIR_FFI_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Opaque engine handle; allocate with sumpair_ffi_new, release with sumpair_ffi_free. */
typedef struct SumpairHandle SumpairHandle;

/* FFI envelope/API version (currently 1). */
uint32_t sumpair_ffi_api_version(void);

/* Allocate an engine handle, or NULL if initialization fails. */
SumpairHandle *sumpair_ffi_new(void);

/* Free an engine handle; NULL is a no-op. */
void sumpair_ffi_free(SumpairHandle *handle);

/*
 * Handle one request:
 *   {"op":"<name>", ...params}
 * and return a newly allocated JSON response:
 *   {"ok":true,"result":<value>}
 *   {"ok":false,"error":{"code":"<machine_code>","message":"<display text>"}}
 *
 * The returned string must be released with sumpair_ffi_string_free.
 * The handle is internally synchronized; concurrent calls are serialized.
 */
char *sumpair_ffi_call(SumpairHandle *handle, const char *request_json);

/* Free a response string returned by sumpair_ffi_call; NULL is a no-op. */
void sumpair_ffi_string_free(char *text);

#ifdef __cplusplus
}
#endif

#endif /* SUMPAIR_FFI_H */
