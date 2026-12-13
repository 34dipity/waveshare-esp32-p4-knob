#pragma once

#define ESP_LOG_NONE 0
#define ESP_LOG_INFO 3
#define ESP_LOG_DEBUG 4

#define LOG_LOCAL_LEVEL ESP_LOG_NONE

#define ESP_LOGE(tag, format, ...) ((void)(tag))
#define ESP_LOGW(tag, format, ...) ((void)(tag))
#define ESP_LOGI(tag, format, ...) ((void)(tag))
#define ESP_LOGD(tag, format, ...) ((void)(tag))
#define ESP_LOGV(tag, format, ...) ((void)(tag))
#define ESP_EARLY_LOGE(tag, format, ...) ((void)(tag))

static inline void esp_log_level_set(const char *tag, int level)
{
    (void)tag;
    (void)level;
}

static inline void esp_log_write(int level, const char *tag, const char *format, ...)
{
    (void)level;
    (void)tag;
    (void)format;
}
