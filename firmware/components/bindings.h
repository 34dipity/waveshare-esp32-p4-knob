#include "sdkconfig.h"

#include "esp_chip_info.h"
#include "esp_idf_version.h"
#include "soc/interrupts.h"
#include "driver/sdmmc_host.h"
#include "sdmmc_cmd.h"
#include "esp_private/sdmmc_common.h"
#include "sd_pwr_ctrl_by_on_chip_ldo.h"
#include "esp_bluedroid_hci.h"
#include "../../vendor/esp-extconn/priv_include/target/esp32/if_ebuf.h"

#if ESP_IDF_VERSION_MAJOR == 6
#include "driver/sd_host.h"
#include "esp_private/esp_gpio_reserve.h"
sd_host_slot_handle_t sdmmc_get_slot_handle(int slot_id);
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
enum { P4KNOB_SCHEDULER_NOT_STARTED = taskSCHEDULER_NOT_STARTED };
void p4knob_start_secondary_scheduler(void);
#endif

void sip_register_tx_data_cb(esp_err_t (*send)(esf_buf_t *));
void sip_register_tx_cmd_cb(esp_err_t (*send)(uint32_t, uint32_t, void *));
void sip_register_get_coex_status_cb(int (*status)(void));
void coex_schm_status_set(uint16_t, uint16_t, uint16_t);
void sip_rx_process(uint8_t *, uint32_t);
bool esp_wifi_is_tx_callback(esf_buf_t *);
void net80211_en_txdq(esf_buf_t *);
void esp_sip_txd_post(void);
void esp_sip_recycle(esf_buf_t *);
void esf_buf_recycle(esf_buf_t *);
#include "driver/gptimer.h"
#include "esp_private/usb_phy.h"

#if defined(CONFIG_BT_ENABLED) && defined(CONFIG_BT_BLUEDROID_ENABLED)
#include "esp_bt_defs.h"
#include "esp_bt_device.h"
#include "esp_bt_main.h"
#include "esp_hidd.h"

#ifdef CONFIG_BT_BLE_ENABLED
#include "esp_gap_ble_api.h"
#include "esp_gatt_common_api.h"
#include "esp_gatt_defs.h"
#ifdef CONFIG_BT_GATTC_ENABLE
#include "esp_gattc_api.h"
#endif
#ifdef CONFIG_BT_GATTS_ENABLE
#include "esp_gatts_api.h"
#include "esp_hidd_gatts.h"
#endif
#endif

#ifdef CONFIG_BT_CLASSIC_ENABLED
#include "esp_gap_bt_api.h"
#ifdef CONFIG_BT_HID_DEVICE_ENABLED
#include "esp_hidd_api.h"
#endif
#endif
#endif
