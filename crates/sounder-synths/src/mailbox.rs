//! The hand-over of a value from the main thread to the audio thread
//! without a lock and without an allocation or a free in the audio thread.

use std::sync::atomic::{AtomicPtr, Ordering};

/// The hand-over of a `T` from the main thread to the audio thread.
///
/// The main thread posts a new value ([`Mailbox::post`]). The audio thread
/// swaps it with its value ([`Mailbox::take`]) and keeps the old one in the
/// mailbox. The next post frees the old value in the main thread.
#[derive(Debug)]
pub struct Mailbox<T> {
    /// The new value for the audio thread, or null.
    pending: AtomicPtr<T>,
    /// The old value from the audio thread, or null. Only the audio thread sets it.
    retired: AtomicPtr<T>,
}

impl<T> Default for Mailbox<T> {
    fn default() -> Self {
        Self {
            pending: AtomicPtr::new(std::ptr::null_mut()),
            retired: AtomicPtr::new(std::ptr::null_mut()),
        }
    }
}

impl<T: Send> Mailbox<T> {
    /// Give `value` to the audio thread. Main thread only: it frees the
    /// values that the audio thread is done with.
    pub fn post(&self, value: Box<T>) {
        free(self.retired.swap(std::ptr::null_mut(), Ordering::AcqRel));
        free(self.pending.swap(Box::into_raw(value), Ordering::AcqRel));
    }

    /// Give a posted value to `swap` (audio thread). `swap` exchanges it
    /// with the value of the engine. Nothing happens while the old value of
    /// the last swap waits for the main thread.
    pub fn take(&self, swap: impl FnOnce(&mut T)) {
        // Only this thread makes `retired` not null: the check stays true until the store.
        if !self.retired.load(Ordering::Acquire).is_null() {
            return;
        }
        let pointer = self.pending.swap(std::ptr::null_mut(), Ordering::AcqRel);
        if pointer.is_null() {
            return;
        }
        // SAFETY: `post` made the pointer with `Box::into_raw`, and the swap
        // to null gave it to this thread alone.
        swap(unsafe { &mut *pointer });
        self.retired.store(pointer, Ordering::Release);
    }
}

impl<T> Drop for Mailbox<T> {
    fn drop(&mut self) {
        free(*self.pending.get_mut());
        free(*self.retired.get_mut());
    }
}

/// Free a value of a [`Mailbox`], if the pointer is not null.
fn free<T>(pointer: *mut T) {
    if !pointer.is_null() {
        // SAFETY: the mailbox pointers come from `Box::into_raw`, and the
        // caller took the pointer out of the mailbox: nobody else has it.
        drop(unsafe { Box::from_raw(pointer) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mailbox_swaps_the_value_and_frees_the_old_one() {
        let mailbox = Mailbox::<Vec<u8>>::default();
        let mut engine = Vec::new();
        mailbox.post(Box::new(vec![1]));
        mailbox.take(|value| std::mem::swap(&mut engine, value));
        assert_eq!(engine, [1]);
        // The old value waits: a second post frees it and the next take works.
        mailbox.post(Box::new(vec![2, 3]));
        mailbox.take(|value| std::mem::swap(&mut engine, value));
        assert_eq!(engine, [2, 3]);
        mailbox.take(|_| panic!("no new value"));
    }
}
