//! Flush-to-zero for the threads that run DSP.
//!
//! A value below the smallest normal `f32` (about 1e-38) is a subnormal
//! number. The CPU computes with subnormal numbers up to 100 times slower. A
//! filter or a reverb tail that decays to silence makes them in each sample,
//! so a silent track can cost more than a loud one. Flush-to-zero (FTZ) and
//! denormals-are-zero (DAZ) make the CPU use 0 for them. The difference in
//! the sound is below -700 dB.
//!
//! The mode is a setting of each thread. Call [`flush_denormals`] once at the
//! start of each thread that runs DSP: the audio callback, the workers and
//! the offline render.

/// Turn on flush-to-zero and denormals-are-zero for the calling thread.
///
/// On x86_64 this sets the FTZ (bit 15) and DAZ (bit 6) bits of the MXCSR
/// register. On aarch64 it sets the FZ bit (24) of the FPCR register. On other
/// targets it does nothing. The call is cheap and does not allocate, so the
/// audio callback can call it for each block.
pub fn flush_denormals() {
    #[cfg(target_arch = "x86_64")]
    {
        const FTZ_DAZ: u32 = 0x8040;
        let mut mxcsr: u32 = 0;
        // SAFETY: `stmxcsr` and `ldmxcsr` read and write the SSE control
        // register of this thread only. SSE is part of each x86_64 CPU. Only
        // the FTZ and DAZ bits change: the rounding mode and the exception
        // masks stay as they are.
        unsafe {
            std::arch::asm!("stmxcsr [{}]", in(reg) &mut mxcsr, options(nostack));
            if mxcsr & FTZ_DAZ != FTZ_DAZ {
                let value = mxcsr | FTZ_DAZ;
                std::arch::asm!("ldmxcsr [{}]", in(reg) &value, options(nostack, readonly));
            }
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        const FZ: u64 = 1 << 24;
        // SAFETY: `mrs` and `msr` read and write the floating-point control
        // register of this thread only. Only the FZ bit changes.
        unsafe {
            let fpcr: u64;
            std::arch::asm!("mrs {}, fpcr", out(reg) fpcr, options(nomem, nostack));
            if fpcr & FZ == 0 {
                std::arch::asm!("msr fpcr, {}", in(reg) fpcr | FZ, options(nomem, nostack));
            }
        }
    }
}

/// Tell if flush-to-zero is on for the calling thread.
pub fn denormals_flushed() -> bool {
    let tiny = std::hint::black_box(f32::MIN_POSITIVE);
    std::hint::black_box(tiny * 0.5) == 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flush_makes_subnormal_results_zero_on_this_thread_only() {
        let other = std::thread::spawn(|| {
            flush_denormals();
            denormals_flushed()
        });
        let flushed_there = other.join().unwrap();
        if cfg!(any(target_arch = "x86_64", target_arch = "aarch64")) {
            assert!(flushed_there);
            // The test thread keeps the default mode.
            assert!(!denormals_flushed());
        }
    }
}
