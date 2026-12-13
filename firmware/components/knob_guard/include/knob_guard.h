#pragma once

#include <stdbool.h>
#include <stdint.h>

#include "esp_err.h"

#ifdef __cplusplus
extern "C" {
#endif

esp_err_t knob_guard_init(void);

bool knob_guard_hold(void);

void knob_guard_release(void);

uint32_t knob_guard_repairs(void);

#ifdef __cplusplus
}
#endif
