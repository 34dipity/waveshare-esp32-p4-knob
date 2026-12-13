idf_component_register(SRCS "knob_supply.c"
                       PRIV_REQUIRES sdmmc)

foreach(shared sd_pwr_ctrl_new_on_chip_ldo sd_pwr_ctrl_del_on_chip_ldo)
    target_link_libraries(${COMPONENT_LIB} INTERFACE "-Wl,--wrap=${shared}")
    target_link_libraries(${COMPONENT_LIB} INTERFACE "-u __wrap_${shared}")
endforeach()
