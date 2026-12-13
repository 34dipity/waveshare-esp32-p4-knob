#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "esp_err.h"

void trace_section(const char *name);

void trace_mute(bool muted);

void trace_bytes(const uint8_t *bytes, size_t length);

esp_err_t trace_write_outcome(void);

esp_err_t trace_read_outcome(uint8_t *bytes, size_t length);

void trace_result(esp_err_t result);

void script_answer(const uint8_t *bytes, size_t length);

void script_failed_writes(unsigned count);

void script_failed_reads(unsigned count);

void script_require_spent(void);
