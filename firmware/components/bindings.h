#include "sdkconfig.h"

#include "esp_chip_info.h"
#include "esp_extconn.h"
#include "knob_card.h"
#include "knob_guard.h"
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
