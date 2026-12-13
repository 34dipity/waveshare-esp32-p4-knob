#include <stddef.h>
#include <sys/lock.h>

#include "esp_err.h"
#include "sd_pwr_ctrl_by_on_chip_ldo.h"

esp_err_t __real_sd_pwr_ctrl_new_on_chip_ldo(const sd_pwr_ctrl_ldo_config_t *configs, sd_pwr_ctrl_handle_t *ret_hdl);
esp_err_t __real_sd_pwr_ctrl_del_on_chip_ldo(sd_pwr_ctrl_handle_t handle);

static _lock_t s_lock;
static sd_pwr_ctrl_handle_t s_shared;
static int s_channel;
static unsigned s_holders;

esp_err_t __wrap_sd_pwr_ctrl_new_on_chip_ldo(const sd_pwr_ctrl_ldo_config_t *configs, sd_pwr_ctrl_handle_t *ret_hdl)
{
    if (configs == NULL || ret_hdl == NULL) {
        return __real_sd_pwr_ctrl_new_on_chip_ldo(configs, ret_hdl);
    }
    _lock_acquire(&s_lock);
    if (s_holders != 0 && configs->ldo_chan_id != s_channel) {
        _lock_release(&s_lock);
        return __real_sd_pwr_ctrl_new_on_chip_ldo(configs, ret_hdl);
    }
    esp_err_t claimed = ESP_OK;
    if (s_holders == 0) {
        claimed = __real_sd_pwr_ctrl_new_on_chip_ldo(configs, &s_shared);
        s_channel = configs->ldo_chan_id;
    }
    if (claimed == ESP_OK) {
        s_holders++;
        *ret_hdl = s_shared;
    }
    _lock_release(&s_lock);
    return claimed;
}

esp_err_t __wrap_sd_pwr_ctrl_del_on_chip_ldo(sd_pwr_ctrl_handle_t handle)
{
    _lock_acquire(&s_lock);
    if (s_holders == 0 || handle != s_shared) {
        _lock_release(&s_lock);
        return __real_sd_pwr_ctrl_del_on_chip_ldo(handle);
    }
    s_holders--;
    esp_err_t released = ESP_OK;
    if (s_holders == 0) {
        released = __real_sd_pwr_ctrl_del_on_chip_ldo(s_shared);
        s_shared = NULL;
    }
    _lock_release(&s_lock);
    return released;
}
