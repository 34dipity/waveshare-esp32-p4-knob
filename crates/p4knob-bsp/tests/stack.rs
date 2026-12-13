use p4knob_bsp::stack::{MAIN_STACK_BYTES, TASKS_FUTURE_BYTES};

#[test]
fn the_task_future_and_state_share_eight_kibibytes_of_the_main_stack() {
    assert_eq!(MAIN_STACK_BYTES, 65_536);
    assert_eq!(TASKS_FUTURE_BYTES, 8192);
}
