#include <stdbool.h>

#include "esp_err.h"
#include "esp_log.h"

static const char *TAG = "knob_coprocessor";

esp_err_t __real_esp_extconn_boot(void);
esp_err_t __real_esp_extconn_fw_init(void *config);

static bool s_loaded;

esp_err_t __wrap_esp_extconn_boot(void)
{
    if (s_loaded) {
        ESP_LOGE(TAG, "The coprocessor took its firmware once, so only a restart of the program starts it again");
        return ESP_ERR_INVALID_STATE;
    }
    return __real_esp_extconn_boot();
}

esp_err_t __wrap_esp_extconn_fw_init(void *config)
{
    s_loaded = true;
    return __real_esp_extconn_fw_init(config);
}
