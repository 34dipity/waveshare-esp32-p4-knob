#pragma once

#include "esp_err.h"
#include "esp_lcd_types.h"

typedef struct esp_lcd_dsi_bus_t *esp_lcd_dsi_bus_handle_t;

typedef struct {
    esp_lcd_video_timing_t video_timing;
} esp_lcd_dpi_panel_config_t;

esp_err_t esp_lcd_new_panel_dpi(esp_lcd_dsi_bus_handle_t bus, const esp_lcd_dpi_panel_config_t *panel_config,
                                esp_lcd_panel_handle_t *ret_panel);
