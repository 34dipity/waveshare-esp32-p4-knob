#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>

#include "audio_codec_if.h"
#include "driver/i2c_master.h"
#include "es7210_adc.h"
#include "es7210_proc_priv.h"
#include "esp_codec_dev_types.h"
#include "recorder.h"

#define DEFINITION_ADDRESS 0x80
#define BUS_HERTZ 400000
#define MICROPHONE_LABELS "FL,FR"

#define SAMPLE_RATE 16000
#define SAMPLE_BITS 16
#define CHANNELS 2
#define MASTER_CLOCK_MULTIPLE 256

#define TRANSFER_TIMEOUT_MS 100

#define OPEN_READS 14
#define FORMAT_READS 2
#define START_READS 10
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

const esp_audio_hw_alc_t es7210_alc_ops = {0};
const esp_audio_hw_mute_t es7210_mute_ops = {0};

static void stop(const char *reason)
{
    fflush(stdout);
    fprintf(stderr, "input codec harness: %s\n", reason);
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
    es7210_codec_cfg_t definition = {
        .ctrl_if = &control.base,
        .sys_cfg = {.is_master = false, .no_mclk = false},
        .adc_cfg = {.digital_mic = false, .label = MICROPHONE_LABELS},
    };
    section("open", state, OPEN_READS, answer);
    const audio_codec_if_t *codec = es7210_codec_new(&definition);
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
    result(codec->hw_base.set_fs(&codec->hw_base, &format, ESP_CODEC_DEV_TYPE_IN));

    section("start", state, START_READS, answer);
    result(codec->adc_if->ops.enable(codec, true));

    section("stop", state, STOP_READS, answer);
    result(codec->adc_if->ops.enable(codec, false));

    script_require_spent();
    free((void *)codec);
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
