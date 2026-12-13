idf_component_register(SRCS "knob_coprocessor.c"
                       PRIV_REQUIRES log)

idf_component_optional_requires(PRIVATE esp-extconn espressif__esp-extconn)

foreach(step esp_extconn_boot esp_extconn_fw_init)
    target_link_libraries(${COMPONENT_LIB} INTERFACE "-Wl,--wrap=${step}")
    target_link_libraries(${COMPONENT_LIB} INTERFACE "-u __wrap_${step}")
endforeach()
