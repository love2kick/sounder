//! A part of a device that changes in a short fade: the old and the new part run
//! next to each other for 10 ms.

/// The length of the fade in seconds.
const FADE_SECONDS: f32 = 0.01;

/// A part `T` and the next one during a fade.
///
/// A device of an older project can keep its jumps (see [`Swap::set_soft`]).
#[derive(Debug, Clone, Copy)]
pub(super) struct Swap<T> {
    /// The part that sounds, or the old one during a fade.
    pub(super) now: T,
    /// The new part during a fade.
    pub(super) next: Option<T>,
    /// The frames of the fade that are over.
    done: u32,
    fade_frames: u32,
    is_soft: bool,
}

impl<T> Swap<T> {
    /// Start with a part at a sample rate in Hz.
    pub(super) fn new(part: T, rate: f32) -> Self {
        Self {
            now: part,
            next: None,
            done: 0,
            fade_frames: ((FADE_SECONDS * rate) as u32).max(1),
            is_soft: true,
        }
    }

    /// Set if a new part comes in a fade. Without it the part changes at once.
    pub(super) fn set_soft(&mut self, is_soft: bool) {
        self.is_soft = is_soft;
    }

    /// Tell if a new part comes in a fade.
    pub(super) fn is_soft(&self) -> bool {
        self.is_soft
    }

    /// Tell if a fade runs. A new part must wait for its end.
    pub(super) fn is_fading(&self) -> bool {
        self.next.is_some()
    }

    /// Go to a new part.
    pub(super) fn go_to(&mut self, part: T) {
        debug_assert!(!self.is_fading());
        if self.is_soft {
            (self.next, self.done) = (Some(part), 0);
        } else {
            self.now = part;
        }
    }

    /// Move the fade one frame. Give the level of the new part, or `None`
    /// while only [`Swap::now`] sounds.
    #[inline]
    pub(super) fn advance(&mut self) -> Option<f32> {
        self.next.as_ref()?;
        self.done += 1;
        if self.done < self.fade_frames {
            return Some(self.done as f32 / self.fade_frames as f32);
        }
        if let Some(next) = self.next.take() {
            self.now = next;
        }
        None
    }
}

/// Go from `a` to `b` by `part`.
#[inline(always)]
pub(super) fn blend(a: f32, b: f32, part: f32) -> f32 {
    a + (b - a) * part
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_fades_in_ten_milliseconds_or_jumps() {
        let mut swap = Swap::new(1, 1_000.0);
        assert_eq!(swap.advance(), None);
        swap.go_to(2);
        let levels: Vec<f32> = std::iter::from_fn(|| swap.advance()).collect();
        assert_eq!(levels.len(), 9);
        assert!(levels.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!((swap.now, swap.next, swap.is_fading()), (2, None, false));
        swap.set_soft(false);
        swap.go_to(3);
        assert_eq!((swap.now, swap.is_fading()), (3, false));
    }
}
