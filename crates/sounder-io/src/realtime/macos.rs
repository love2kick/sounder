//! Real-time priority on macOS: the time constraint policy of the kernel.
//!
//! CoreAudio gives its own audio thread this policy, so [`raise`] changes only the worker
//! threads. The workers do not join the audio workgroup of the device: `cpal` does not
//! give the audio unit, and each change of the device needs a new workgroup. Without it, the
//! system can put workers on the efficiency cores under a high load.

use mach2::kern_return::KERN_SUCCESS;
use mach2::mach_time::{mach_timebase_info, mach_timebase_info_data_t};
use mach2::thread_policy::{
    THREAD_TIME_CONSTRAINT_POLICY, THREAD_TIME_CONSTRAINT_POLICY_COUNT, thread_policy_get,
    thread_policy_set, thread_time_constraint_policy,
};

use super::constraint::ticks;

/// The time of 128 frames at 48 kHz in nanoseconds: the workers finish their part of a
/// small block in this time. The kernel starts a new period for a thread that needs longer.
const PERIOD_NANOS: u64 = 2_666_667;

const NONE: thread_time_constraint_policy = thread_time_constraint_policy {
    period: 0,
    computation: 0,
    constraint: 0,
    preemptible: 0,
};

/// Tell if the thread has the time constraint policy already.
fn is_raised(thread: libc::mach_port_t) -> bool {
    let mut policy = NONE;
    let mut count = THREAD_TIME_CONSTRAINT_POLICY_COUNT;
    // The kernel sets it to 1 if the thread has another policy.
    let mut default = 0;
    // SAFETY: the structure has `count` integers to write into.
    let result = unsafe {
        thread_policy_get(
            thread,
            THREAD_TIME_CONSTRAINT_POLICY,
            (&raw mut policy).cast(),
            &mut count,
            &mut default,
        )
    };
    result == KERN_SUCCESS && default == 0
}

/// Give the calling thread the time constraint policy, if it does not have it.
///
/// Does not allocate in the program.
///
/// # Errors
///
/// Gives the error code of the kernel.
pub(super) fn raise() -> Result<(), u32> {
    // SAFETY: the calling thread exists. The call makes no new right for the port.
    let thread = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
    if is_raised(thread) {
        return Ok(());
    }
    let mut base = mach_timebase_info_data_t { numer: 0, denom: 0 };
    // SAFETY: `base` is valid to write into.
    unsafe { mach_timebase_info(&mut base) };
    let period = ticks(PERIOD_NANOS, base.numer, base.denom);
    let mut policy = thread_time_constraint_policy {
        period,
        computation: period / 2,
        constraint: period,
        preemptible: 1,
    };
    // SAFETY: the structure has the number of integers that the count tells.
    let result = unsafe {
        thread_policy_set(
            thread,
            THREAD_TIME_CONSTRAINT_POLICY,
            (&raw mut policy).cast(),
            THREAD_TIME_CONSTRAINT_POLICY_COUNT,
        )
    };
    if result == KERN_SUCCESS {
        Ok(())
    } else {
        Err(result.cast_unsigned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_raised_thread_has_the_policy() {
        std::thread::spawn(|| {
            // SAFETY: the calling thread exists.
            let thread = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
            assert!(!is_raised(thread));
            assert_eq!(raise(), Ok(()));
            assert!(is_raised(thread));
        })
        .join()
        .unwrap();
    }
}
