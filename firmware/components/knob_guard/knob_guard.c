/*
 * SPDX-FileCopyrightText: 2026 Waveshare
 *
 * SPDX-License-Identifier: Apache-2.0
 *
 * The guard derives from the system timer guard of haptic_service.c in the Waveshare example repository.
 * This project changed it: the guard stands alone with its own hold and release, and it keeps no motor state.
 */

#include <inttypes.h>
#include <stdatomic.h>

#include "driver/gptimer.h"
#include "esp_attr.h"
#include "esp_check.h"
#include "esp_cpu.h"
#include "esp_log.h"
#include "esp_rom_sys.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "hal/systimer_ll.h"
#include "soc/soc_caps.h"

#include "knob_guard.h"

#ifdef SYSTIMER_LL_COUNTER_NUM
#define GUARD_COUNTERS SYSTIMER_LL_COUNTER_NUM
#else
#define GUARD_COUNTERS SOC_SYSTIMER_COUNTER_NUM
#endif

#define GUARD_PERIOD_US 500
#define GUARD_TAIL_US (200 * 1000)
#define SYSTIMER_TICKS_PER_US 16

static const char *TAG = "knob_guard";

static gptimer_handle_t s_timer;
static esp_timer_handle_t s_tail;
static SemaphoreHandle_t s_lock;
static bool s_running;
static uint64_t s_last[GUARD_COUNTERS];
static uint32_t s_last_cycles;
static uint32_t s_cycles_per_us;
static atomic_uint s_repairs;
static uint32_t s_reported;

static uint64_t IRAM_ATTR counter_read(uint32_t unit)
{
    systimer_ll_counter_snapshot(&SYSTIMER, unit);
    while (!systimer_ll_is_counter_value_valid(&SYSTIMER, unit)) {
    }
    uint32_t low;
    uint32_t high;
    uint32_t low_again = systimer_ll_get_counter_value_low(&SYSTIMER, unit);
    do {
        low = low_again;
        high = systimer_ll_get_counter_value_high(&SYSTIMER, unit);
        low_again = systimer_ll_get_counter_value_low(&SYSTIMER, unit);
    } while (low_again != low);
    return ((uint64_t)high << 32) | low;
}

static void sample(void)
{
    s_last_cycles = esp_cpu_get_cycle_count();
    for (uint32_t unit = 0; unit < GUARD_COUNTERS; unit++) {
        s_last[unit] = counter_read(unit);
    }
}

static bool IRAM_ATTR check(gptimer_handle_t timer, const gptimer_alarm_event_data_t *event, void *context)
{
    (void)timer;
    (void)event;
    (void)context;
    const uint32_t cycles = esp_cpu_get_cycle_count();
    const uint64_t elapsed = (uint64_t)(cycles - s_last_cycles) * SYSTIMER_TICKS_PER_US / s_cycles_per_us;
    s_last_cycles = cycles;
    for (uint32_t unit = 0; unit < GUARD_COUNTERS; unit++) {
        uint64_t value = counter_read(unit);
        if (value < s_last[unit]) {
            value = s_last[unit] + elapsed;
            systimer_ll_set_counter_value(&SYSTIMER, unit, value);
            systimer_ll_apply_counter_value(&SYSTIMER, unit);
            atomic_fetch_add(&s_repairs, 1);
        }
        s_last[unit] = value;
    }
    return false;
}

static void stop(void *argument)
{
    (void)argument;
    xSemaphoreTake(s_lock, portMAX_DELAY);
    if (s_running) {
        gptimer_stop(s_timer);
        s_running = false;
    }
    const uint32_t repairs = atomic_load(&s_repairs);
    const uint32_t unreported = repairs - s_reported;
    s_reported = repairs;
    xSemaphoreGive(s_lock);
    if (unreported != 0) {
        ESP_LOGW(TAG, "put the system timer back %" PRIu32 " times while the motor ran", unreported);
    }
}

esp_err_t knob_guard_init(void)
{
    if (s_timer != NULL) {
        return ESP_OK;
    }
    s_cycles_per_us = esp_rom_get_cpu_ticks_per_us();
    s_lock = xSemaphoreCreateMutex();
    ESP_RETURN_ON_FALSE(s_lock != NULL, ESP_ERR_NO_MEM, TAG, "create guard lock failed");
    const esp_timer_create_args_t tail = {
        .callback = stop,
        .name = "knob_guard",
    };
    ESP_RETURN_ON_ERROR(esp_timer_create(&tail, &s_tail), TAG, "create guard tail failed");
    const gptimer_config_t config = {
        .clk_src = GPTIMER_CLK_SRC_DEFAULT,
        .direction = GPTIMER_COUNT_UP,
        .resolution_hz = 1000 * 1000,
    };
    gptimer_handle_t timer = NULL;
    ESP_RETURN_ON_ERROR(gptimer_new_timer(&config, &timer), TAG, "create guard timer failed");
    const gptimer_alarm_config_t alarm = {
        .alarm_count = GUARD_PERIOD_US,
        .flags.auto_reload_on_alarm = true,
    };
    const gptimer_event_callbacks_t callbacks = {
        .on_alarm = check,
    };
    esp_err_t result = gptimer_set_alarm_action(timer, &alarm);
    if (result == ESP_OK) {
        result = gptimer_register_event_callbacks(timer, &callbacks, NULL);
    }
    if (result == ESP_OK) {
        result = gptimer_enable(timer);
    }
    if (result != ESP_OK) {
        gptimer_del_timer(timer);
        return result;
    }
    s_timer = timer;
    return ESP_OK;
}

bool knob_guard_hold(void)
{
    if (s_timer == NULL) {
        return false;
    }
    esp_timer_stop(s_tail);
    xSemaphoreTake(s_lock, portMAX_DELAY);
    if (!s_running) {
        sample();
        s_running = gptimer_start(s_timer) == ESP_OK;
    }
    const bool running = s_running;
    xSemaphoreGive(s_lock);
    return running;
}

void knob_guard_release(void)
{
    if (s_timer == NULL) {
        return;
    }
    esp_timer_stop(s_tail);
    if (esp_timer_start_once(s_tail, GUARD_TAIL_US) != ESP_OK) {
        stop(NULL);
    }
}

uint32_t knob_guard_repairs(void)
{
    return atomic_load(&s_repairs);
}
