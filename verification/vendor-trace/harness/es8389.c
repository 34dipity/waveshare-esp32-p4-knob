#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>

#include "audio_codec_ctrl_ref.h"
#include "audio_codec_gpio_if.h"
#include "audio_codec_if.h"
#include "driver/gpio.h"
#include "driver/i2c_master.h"
#include "es8389_codec.h"
#include "esp_codec_dev_types.h"
#include "recorder.h"

#define DEFINITION_ADDRESS 0x20
#define BUS_HERTZ 400000
#define AMPLIFIER_PIN 53
#define AMPLIFIER_ON_AT_LOW false

#define SAMPLE_RATE 16000
#define SAMPLE_BITS 16
#define CHANNELS 2
#define MASTER_CLOCK_MULTIPLE 256

#define TRANSFER_TIMEOUT_MS 100

#define OPEN_READS 3
#define FORMAT_READS 6
#define START_READS 2
#define STOP_READS 2

struct i2c_master_bus_t {
    int unused;
};

typedef struct {
    audio_codec_ctrl_if_t base;
    i2c_master_dev_handle_t device;
} control_t;

static struct i2c_master_bus_t bus;
static control_t control;

static void stop(const char *reason)
{
    fflush(stdout);
    fprintf(stderr, "playback codec harness: %s\n", reason);
    exit(EXIT_FAILURE);
}

static bool control_is_open(const audio_codec_ctrl_if_t *ctrl)
{
    return ((const control_t *)ctrl)->device != NULL;
}

static int control_write(const audio_codec_ctrl_if_t *ctrl, int reg, int reg_len, void *data, int data_len)
{
    if (reg_len != 1 || data_len != 1) {
        stop("the driver wrote a register of another width");
    }
    const uint8_t bytes[2] = {(uint8_t)reg, *(const uint8_t *)data};
    const esp_err_t written =
        i2c_master_transmit(((const control_t *)ctrl)->device, bytes, sizeof(bytes), TRANSFER_TIMEOUT_MS);
    return written == ESP_OK ? ESP_CODEC_DEV_OK : ESP_CODEC_DEV_WRITE_FAIL;
}

static int control_read(const audio_codec_ctrl_if_t *ctrl, int reg, int reg_len, void *data, int data_len)
{
    if (reg_len != 1 || data_len != 1) {
        stop("the driver read a register of another width");
    }
    const uint8_t start = (uint8_t)reg;
    const esp_err_t read =
        i2c_master_transmit_receive(((const control_t *)ctrl)->device, &start, 1, data, 1, TRANSFER_TIMEOUT_MS);
    return read == ESP_OK ? ESP_CODEC_DEV_OK : ESP_CODEC_DEV_READ_FAIL;
}

static int control_info(const audio_codec_ctrl_if_t *ctrl, audio_codec_ctrl_info_t *info)
{
    (void)ctrl;
    info->type = AUDIO_CODEC_CTRL_I2C;
    info->i2c.addr = DEFINITION_ADDRESS;
    info->i2c.bus_handle = &bus;
    return ESP_CODEC_DEV_OK;
}

static int holders;

int audio_codec_ctrl_ref_acquire(const audio_codec_ctrl_info_t *info)
{
    (void)info;
    return ++holders;
}

int audio_codec_ctrl_ref_release(const audio_codec_ctrl_info_t *info)
{
    (void)info;
    return --holders;
}

static int pin_setup(int16_t pin, audio_gpio_dir_t direction, audio_gpio_mode_t mode)
{
    if (direction != AUDIO_GPIO_DIR_OUT || mode != AUDIO_GPIO_MODE_FLOAT) {
        stop("the driver asked for a pin that isn't a floating output");
    }
    const gpio_config_t config = {.pin_bit_mask = BIT64(pin), .mode = GPIO_MODE_OUTPUT};
    return gpio_config(&config) == ESP_OK ? ESP_CODEC_DEV_OK : ESP_CODEC_DEV_DRV_ERR;
}

static int pin_set(int16_t pin, bool high)
{
    return gpio_set_level(pin, high ? 1 : 0) == ESP_OK ? ESP_CODEC_DEV_OK : ESP_CODEC_DEV_DRV_ERR;
}

static const audio_codec_gpio_if_t PINS = {.setup = pin_setup, .set = pin_set};

static void section(const char *part, const char *state, unsigned reads, uint8_t answer)
{
    char name[64];
    if (snprintf(name, sizeof(name), "%s over %s registers", part, state) >= (int)sizeof(name)) {
        stop("a section name is longer than its buffer");
    }
    trace_section(name);
    for (unsigned read = 0; read < reads; read++) {
        script_answer(&answer, 1);
    }
}

static void result(int code)
{
    trace_result(code == ESP_CODEC_DEV_OK ? ESP_OK : ESP_FAIL);
}

static void life(const char *state, uint8_t answer)
{
    es8389_codec_cfg_t definition = {
        .ctrl_if = &control.base,
        .gpio_if = &PINS,
        .sys_cfg = {.is_master = false, .no_mclk = false},
        .pa_cfg = {.pa_pin = AMPLIFIER_PIN, .pa_active_low = AMPLIFIER_ON_AT_LOW},
    };
    section("open", state, OPEN_READS, answer);
    const audio_codec_if_t *codec = es8389_codec_new(&definition);
    if (codec == NULL) {
        trace_result(ESP_FAIL);
        stop("the driver didn't open the codec");
    }
    trace_result(ESP_OK);

    section("format", state, FORMAT_READS, answer);
    esp_codec_dev_sample_info_t format = {
        .bits_per_sample = SAMPLE_BITS,
        .channel = CHANNELS,
        .sample_rate = SAMPLE_RATE,
        .mclk_multiple = MASTER_CLOCK_MULTIPLE,
    };
    result(codec->hw_base.set_fs(&codec->hw_base, &format, ESP_CODEC_DEV_TYPE_OUT));

    section("start", state, START_READS, answer);
    result(codec->dac_if->ops.enable(codec, true));

    section("stop", state, STOP_READS, answer);
    result(codec->dac_if->ops.enable(codec, false));

    script_require_spent();
    free((void *)codec);
    holders = 0;
}

int main(void)
{
    trace_section("channel");
    const i2c_device_config_t device = {
        .device_address = DEFINITION_ADDRESS >> 1,
        .scl_speed_hz = BUS_HERTZ,
    };
    control.base.is_open = control_is_open;
    control.base.read_reg = control_read;
    control.base.write_reg = control_write;
    control.base.get_info = control_info;
    trace_result(i2c_master_bus_add_device(&bus, &device, &control.device));

    life("clear", 0x00);
    life("set", 0xFF);

    trace_mute(true);
    if (i2c_master_bus_rm_device(control.device) != ESP_OK) {
        stop("the recorder kept the device");
    }
    return EXIT_SUCCESS;
}
