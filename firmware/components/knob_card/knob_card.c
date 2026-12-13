#include "knob_card.h"

#include <stdbool.h>
#include <stddef.h>

#include "driver/sdmmc_host.h"
#include "esp_vfs_fat.h"
#include "sd_pwr_ctrl_by_on_chip_ldo.h"
#include "sdmmc_cmd.h"

#define KNOB_CARD_ROOT "/sdcard"
#define KNOB_CARD_FILES 5
#define KNOB_CARD_UNIT 65536
#define KNOB_CARD_WIDTH 4

static sd_pwr_ctrl_handle_t s_supply;
static sdmmc_card_t *s_card;

static knob_card_answer_t answer_of(knob_card_state_t state)
{
    knob_card_answer_t answer = {.state = state, .size_bytes = 0, .free_bytes = 0};
    return answer;
}

static void leave(void)
{
    esp_vfs_fat_sdcard_unmount(KNOB_CARD_ROOT, s_card);
    s_card = NULL;
}

static esp_err_t mount(const knob_card_wiring_t *wiring)
{
    if (s_supply == NULL) {
        sd_pwr_ctrl_ldo_config_t supply = {.ldo_chan_id = wiring->regulator_channel};
        esp_err_t claimed = sd_pwr_ctrl_new_on_chip_ldo(&supply, &s_supply);
        if (claimed != ESP_OK) {
            s_supply = NULL;
            return claimed;
        }
    }
    sdmmc_host_t host = SDMMC_HOST_DEFAULT();
    host.slot = SDMMC_HOST_SLOT_0;
    host.max_freq_khz = SDMMC_FREQ_HIGHSPEED;
    host.pwr_ctrl_handle = s_supply;
    sdmmc_slot_config_t slot = SDMMC_SLOT_CONFIG_DEFAULT();
    slot.clk = (gpio_num_t)wiring->clock;
    slot.cmd = (gpio_num_t)wiring->command;
    slot.d0 = (gpio_num_t)wiring->data[0];
    slot.d1 = (gpio_num_t)wiring->data[1];
    slot.d2 = (gpio_num_t)wiring->data[2];
    slot.d3 = (gpio_num_t)wiring->data[3];
    slot.width = KNOB_CARD_WIDTH;
    slot.flags = 0;
    esp_vfs_fat_mount_config_t config = {
        .format_if_mount_failed = false,
        .max_files = KNOB_CARD_FILES,
        .allocation_unit_size = KNOB_CARD_UNIT,
    };
    return esp_vfs_fat_sdmmc_mount(KNOB_CARD_ROOT, &host, &slot, &config, &s_card);
}

knob_card_answer_t knob_card_check(const knob_card_wiring_t *wiring)
{
    if (s_card != NULL && sdmmc_get_status(s_card) != ESP_OK) {
        leave();
    }
    if (s_card == NULL) {
        esp_err_t mounted = mount(wiring);
        if (mounted != ESP_OK) {
            s_card = NULL;
            return answer_of(mounted == ESP_FAIL ? KNOB_CARD_UNFORMATTED : KNOB_CARD_SILENT);
        }
    }
    uint64_t total_bytes = 0;
    uint64_t free_bytes = 0;
    if (esp_vfs_fat_info(KNOB_CARD_ROOT, &total_bytes, &free_bytes) != ESP_OK) {
        leave();
        return answer_of(KNOB_CARD_SILENT);
    }
    knob_card_answer_t answer = answer_of(KNOB_CARD_READY);
    answer.size_bytes = (uint64_t)s_card->csd.capacity * (uint64_t)s_card->csd.sector_size;
    answer.free_bytes = free_bytes;
    return answer;
}
