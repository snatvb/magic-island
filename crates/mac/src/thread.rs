use libc::qos_class_t;

pub fn run_in_background_mode() {
    set_qos_class(qos_class_t::QOS_CLASS_BACKGROUND);
}

pub fn leave_background_mode() {
    set_qos_class(qos_class_t::QOS_CLASS_DEFAULT);
}

fn set_qos_class(class: qos_class_t) {
    unsafe {
        libc::pthread_set_qos_class_self_np(class, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn current_qos_class() -> u32 {
        let mut class = qos_class_t::QOS_CLASS_UNSPECIFIED;
        unsafe {
            libc::pthread_get_qos_class_np(libc::pthread_self(), &mut class, std::ptr::null_mut());
        }
        class as u32
    }

    fn spawned_qos_class(steps: fn()) -> u32 {
        std::thread::spawn(move || {
            steps();
            current_qos_class()
        })
        .join()
        .expect("the thread ends")
    }

    #[test]
    fn background_mode_lowers_the_thread_to_background_qos() {
        let qos = spawned_qos_class(run_in_background_mode);
        assert_eq!(qos, qos_class_t::QOS_CLASS_BACKGROUND as u32);
    }

    #[test]
    fn leaving_background_mode_restores_default_qos() {
        let qos = spawned_qos_class(|| {
            run_in_background_mode();
            leave_background_mode();
        });
        assert_eq!(qos, qos_class_t::QOS_CLASS_DEFAULT as u32);
    }
}
