#ifndef TEMPO_FFI_H
#define TEMPO_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct TempoSessionHandle TempoSessionHandle;

TempoSessionHandle *tempo_session_create(void);
void tempo_session_destroy(TempoSessionHandle *handle);
char *tempo_session_call(TempoSessionHandle *handle, const char *request_json);
const uint8_t *tempo_web_asset(const char *path, size_t *out_len);
const char *tempo_base_web_css(void);
const char *tempo_card_runtime_js(void);
void tempo_string_free(char *ptr);

#ifdef __cplusplus
}
#endif

#endif /* TEMPO_FFI_H */
