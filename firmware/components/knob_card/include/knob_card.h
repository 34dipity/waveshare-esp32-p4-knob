#pragma once

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef enum {
    KNOB_CARD_SILENT = 0,
    KNOB_CARD_UNFORMATTED = 1,
    KNOB_CARD_READY = 2,
} knob_card_state_t;

typedef struct {
    knob_card_state_t state;
    uint64_t size_bytes;
    uint64_t free_bytes;
} knob_card_answer_t;

typedef struct {
    int clock;
    int command;
    int data[4];
    int regulator_channel;
} knob_card_wiring_t;

knob_card_answer_t knob_card_check(const knob_card_wiring_t *wiring);

#ifdef __cplusplus
}
#endif
