#include <stdio.h>
#include <stdlib.h>

#include "esp_lcd_co5300.h"
#include "esp_lcd_panel_interface.h"
#include "esp_lcd_panel_io_interface.h"
#include "recorder.h"

#define RESET_PIN 29
#define RESET_ACTIVE_HIGH 0
#define BITS_PER_PIXEL 16
#define PANEL_SIDE 466

static const uint8_t IDENTITY[3] = {0x00, 0x00, 0x00};

static void stop(const char *reason)
{
    fflush(stdout);
    fprintf(stderr, "panel harness: %s\n", reason);
    exit(EXIT_FAILURE);
}

static esp_err_t command_write(esp_lcd_panel_io_t *channel, int command, const void *parameters, size_t size)
{
    (void)channel;
    printf("write %02x", (unsigned)command);
    trace_bytes(parameters, size);
    return trace_write_outcome();
}

static esp_err_t command_read(esp_lcd_panel_io_t *channel, int command, void *bytes, size_t size)
{
    (void)channel;
    printf("read %02x %zu", (unsigned)command, size);
    return trace_read_outcome(bytes, size);
}

static esp_lcd_panel_io_t channel = {
    .rx_param = command_read,
    .tx_param = command_write,
    .tx_color = command_write,
};

static int link_placeholder;

static esp_lcd_panel_handle_t kept_panels[2];
static size_t kept_count;

static esp_lcd_panel_handle_t create(bool on_the_display_link)
{
    static const esp_lcd_dpi_panel_config_t stream = {
        .video_timing = {.h_size = PANEL_SIDE, .v_size = PANEL_SIDE},
    };
    co5300_vendor_config_t vendor = {
        .mipi_config = {
            .dsi_bus = (esp_lcd_dsi_bus_handle_t)&link_placeholder,
            .dpi_config = &stream,
        },
        .flags = {.use_mipi_interface = on_the_display_link},
    };
    const esp_lcd_panel_dev_config_t device = {
        .reset_gpio_num = RESET_PIN,
        .rgb_ele_order = LCD_RGB_ELEMENT_ORDER_RGB,
        .bits_per_pixel = BITS_PER_PIXEL,
        .flags = {.reset_active_high = RESET_ACTIVE_HIGH},
        .vendor_config = &vendor,
    };
    esp_lcd_panel_handle_t panel = NULL;
    trace_result(esp_lcd_new_panel_co5300(&channel, &device, &panel));
    if (panel == NULL) {
        stop("the driver created no panel");
    }
    if (kept_count == sizeof(kept_panels) / sizeof(kept_panels[0])) {
        stop("the harness creates more panels than it keeps");
    }
    kept_panels[kept_count++] = panel;
    return panel;
}

int main(void)
{
    trace_section("create");
    esp_lcd_panel_handle_t panel = create(true);

    trace_section("reset");
    trace_result(panel->reset(panel));

    trace_section("start");
    script_answer(IDENTITY, sizeof(IDENTITY));
    trace_result(panel->init(panel));

    trace_section("start with a failed identity read");
    script_failed_reads(1);
    trace_result(panel->init(panel));

    trace_section("start with a failed write");
    script_answer(IDENTITY, sizeof(IDENTITY));
    script_failed_writes(1);
    trace_result(panel->init(panel));

    trace_section("brightness");
    for (unsigned percent = 0; percent <= 100; percent++) {
        printf("percent %u\n", percent);
        trace_result(esp_lcd_panel_co5300_set_brightness(panel, (uint8_t)percent));
    }
    for (unsigned percent = 101; percent <= 255; percent += 77) {
        printf("percent %u\n", percent);
        trace_result(esp_lcd_panel_co5300_set_brightness(panel, (uint8_t)percent));
    }

    trace_section("display on the serial transport");
    esp_lcd_panel_handle_t serial = create(false);
    if (serial->disp_on_off == NULL) {
        stop("the serial transport has no display switch");
    }
    printf("display on\n");
    trace_result(serial->disp_on_off(serial, true));
    printf("display off\n");
    trace_result(serial->disp_on_off(serial, false));

    trace_section("display switch of the driver on the display link");
    printf("display switch %s\n", panel->disp_on_off == NULL ? "absent" : "present");

    script_require_spent();
    return EXIT_SUCCESS;
}
