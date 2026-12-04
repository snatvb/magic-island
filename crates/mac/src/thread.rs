use libc::qos_class_t;

pub fn run_in_background_mode() {
    unsafe {
        libc::pthread_set_qos_class_self_np(qos_class_t::QOS_CLASS_BACKGROUND, 0);
    }
}
