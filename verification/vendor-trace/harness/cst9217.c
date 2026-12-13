#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "driver/i2c_master.h"
#include "esp_lcd_panel_io.h"
#include "esp_lcd_touch.h"
#include "esp_lcd_touch_cst9217.h"
#include "recorder.h"

#define RESET_PIN 27
#define INTERRUPT_PIN 26
#define BUS_HERTZ 400000
#define PANEL_SIDE 466

#define DEFINITION_ADDRESS 0xB4
#define DEFINITION_CONTROL_PHASE_BYTES 1
#define DEFINITION_DC_BIT_OFFSET 0
#define DEFINITION_COMMAND_BITS 8
#define DEFINITION_PARAMETER_BITS 0
#define DEFINITION_DISABLE_CONTROL_PHASE 1

#define REPORT_BYTES 10
#define CONTACT_STATUS 0x06
#define ACKNOWLEDGE 0xAB

struct i2c_master_bus_t {
    int unused;
};

static const uint8_t CHECK_CODE[4] = {0x00, 0x00, 0x00, 0x00};
static const uint8_t RESOLUTION[4] = {0xD2, 0x01, 0xD2, 0x01};
static const uint8_t PROJECT[4] = {0x00, 0x00, 0x17, 0x92};

static struct i2c_master_bus_t bus;
static esp_lcd_panel_io_handle_t channel;

static const esp_lcd_touch_config_t DEVICE = {
    .x_max = PANEL_SIDE,
    .y_max = PANEL_SIDE,
    .rst_gpio_num = RESET_PIN,
    .int_gpio_num = INTERRUPT_PIN,
    .levels = {.reset = 0, .interrupt = 0},
    .flags = {.swap_xy = 0, .mirror_x = 1, .mirror_y = 1},
};

static void stop(const char *reason)
{
    fflush(stdout);
    fprintf(stderr, "controller harness: %s\n", reason);
    exit(EXIT_FAILURE);
}

static void script_start_answers(void)
{
    script_answer(CHECK_CODE, sizeof(CHECK_CODE));
    script_answer(RESOLUTION, sizeof(RESOLUTION));
    script_answer(PROJECT, sizeof(PROJECT));
}

static void contact(uint8_t report[REPORT_BYTES], unsigned x, unsigned y)
{
    memset(report, 0, REPORT_BYTES);
    report[0] = CONTACT_STATUS;
    report[1] = (uint8_t)(x >> 4);
    report[2] = (uint8_t)(y >> 4);
    report[3] = (uint8_t)(((x & 0x0F) << 4) | (y & 0x0F));
    report[5] = 1;
    report[6] = ACKNOWLEDGE;
}

static void release(uint8_t report[REPORT_BYTES])
{
    memset(report, 0, REPORT_BYTES);
    report[6] = ACKNOWLEDGE;
}

static void write_state(esp_lcd_touch_handle_t controller)
{
    esp_lcd_touch_point_data_t returned[1];
    uint8_t count = 0;
    if (controller->data.points > 0) {
        printf(" stored %u %u", (unsigned)controller->data.coords[0].x, (unsigned)controller->data.coords[0].y);
    } else {
        printf(" stored none");
    }
    if (esp_lcd_touch_get_data(controller, returned, &count, 1) != ESP_OK) {
        stop("the generic layer returned no data");
    }
    if (count > 0) {
        printf(" returned %u %u\n", (unsigned)returned[0].x, (unsigned)returned[0].y);
    } else {
        printf(" returned none\n");
    }
}

static void read_report(esp_lcd_touch_handle_t controller, const uint8_t report[REPORT_BYTES])
{
    script_answer(report, REPORT_BYTES);
    trace_result(esp_lcd_touch_read_data(controller));
    printf("state");
    write_state(controller);
}

static void decode(esp_lcd_touch_handle_t controller, const uint8_t report[REPORT_BYTES])
{
    uint8_t cleared[REPORT_BYTES];
    release(cleared);
    trace_mute(true);
    script_answer(cleared, REPORT_BYTES);
    if (esp_lcd_touch_read_data(controller) != ESP_OK) {
        stop("the driver rejected the clearing release");
    }
    script_answer(report, REPORT_BYTES);
    const esp_err_t result = esp_lcd_touch_read_data(controller);
    trace_mute(false);
    printf("report");
    for (size_t index = 0; index < REPORT_BYTES; index++) {
        printf(" %02x", report[index]);
    }
    if (result == ESP_OK) {
        printf(" ok");
    } else if (result == ESP_ERR_INVALID_RESPONSE) {
        printf(" invalid-response");
    } else {
        stop("the driver returned a result that the decode table doesn't name");
    }
    write_state(controller);
}

static void decode_table(esp_lcd_touch_handle_t controller)
{
    static const unsigned POSITIONS[] = {0, 1, 15, 16, 232, 233, 255, 256, 464, 465, 466, 467, 2048, 4095};
    static const uint8_t COUNTS[] = {0x00, 0x01, 0x02, 0x05, 0x7F, 0x80, 0x81, 0xFF};
    static const uint8_t ACKNOWLEDGES[] = {0x00, 0x0B, 0xAA, 0xAB, 0xAC, 0xBA, 0xFF};
    const size_t positions = sizeof(POSITIONS) / sizeof(POSITIONS[0]);
    uint8_t report[REPORT_BYTES];

    for (size_t column = 0; column < positions; column++) {
        for (size_t row = 0; row < positions; row++) {
            contact(report, POSITIONS[column], POSITIONS[row]);
            decode(controller, report);
        }
    }
    for (unsigned status = 0; status <= 0xFF; status++) {
        contact(report, 100, 300);
        report[0] = (uint8_t)status;
        decode(controller, report);
    }
    for (size_t index = 0; index < sizeof(COUNTS); index++) {
        contact(report, 100, 300);
        report[5] = COUNTS[index];
        decode(controller, report);
    }
    for (size_t index = 0; index < sizeof(ACKNOWLEDGES); index++) {
        contact(report, 100, 300);
        report[6] = ACKNOWLEDGES[index];
        decode(controller, report);
    }
    contact(report, 100, 300);
    report[4] = 0xFF;
    report[7] = 0xFF;
    report[8] = 0xFF;
    report[9] = 0xFF;
    decode(controller, report);
}

int main(void)
{
    uint8_t report[REPORT_BYTES];
    esp_lcd_touch_handle_t controller = NULL;

    trace_section("channel");
    esp_lcd_panel_io_i2c_config_t framing = ESP_LCD_TOUCH_IO_I2C_CST9217_CONFIG();
    if (framing.dev_addr != DEFINITION_ADDRESS >> 1 || framing.control_phase_bytes != DEFINITION_CONTROL_PHASE_BYTES ||
        framing.dc_bit_offset != DEFINITION_DC_BIT_OFFSET || framing.lcd_cmd_bits != DEFINITION_COMMAND_BITS ||
        framing.lcd_param_bits != DEFINITION_PARAMETER_BITS ||
        framing.flags.disable_control_phase != DEFINITION_DISABLE_CONTROL_PHASE) {
        stop("the driver's channel settings differ from the saved device definition");
    }
    framing.scl_speed_hz = BUS_HERTZ;
    trace_result(esp_lcd_new_panel_io_i2c(&bus, &framing, &channel));

    trace_section("start with a silent bus");
    script_failed_writes(5);
    trace_result(esp_lcd_touch_new_i2c_cst9217(channel, &DEVICE, &controller));
    if (controller != NULL) {
        stop("the driver created a controller on a silent bus");
    }

    trace_section("start");
    script_start_answers();
    trace_result(esp_lcd_touch_new_i2c_cst9217(channel, &DEVICE, &controller));
    if (controller == NULL) {
        stop("the driver created no controller");
    }

    trace_section("report with a contact");
    contact(report, 100, 300);
    read_report(controller, report);

    trace_section("report with a wrong acknowledge byte after a contact");
    report[6] = 0x00;
    read_report(controller, report);

    trace_section("report with a release");
    release(report);
    read_report(controller, report);

    trace_section("report after one failed write");
    contact(report, 100, 300);
    script_failed_writes(1);
    read_report(controller, report);

    trace_section("report after one failed read");
    script_failed_reads(1);
    read_report(controller, report);

    trace_section("report with a silent bus");
    script_failed_writes(5);
    trace_result(esp_lcd_touch_read_data(controller));
    printf("state");
    write_state(controller);

    trace_section("report with failed reads");
    script_failed_reads(5);
    trace_result(esp_lcd_touch_read_data(controller));
    printf("state");
    write_state(controller);

    trace_section("decode");
    decode_table(controller);

    trace_section("stop");
    trace_result(esp_lcd_touch_del(controller));

    script_require_spent();
    return EXIT_SUCCESS;
}
