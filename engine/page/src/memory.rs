//! Memory for threads that compute side by side: each keeps the small pieces it gives back.
//!
//! The allocator of the standard library has one lock for all threads. A calculation takes
//! and gives back small pieces of memory all the time, so two threads that both compute
//! wait for each other at that lock. Measured in the page's module (ammonia and borane, in
//! Node), with the run on one thread and the picture of every frame on another: a step of
//! the run took 34 % longer than with the second thread idle. With the memory of this file
//! it takes 4 % longer.
//!
//! Here a thread keeps the pieces it gives back and takes from them first, without a lock.
//! Only a piece it does not have is asked of the standard allocator.
//!
//! - Pieces are kept by size, rounded up to a power of two, from [`SMALLEST`] to
//!   [`LARGEST_KEPT`] bytes. A larger piece goes straight to the standard allocator: such
//!   pieces are few, and the calculations that take them are long.
//! - Of each size a thread keeps at most [`KEPT_OF_EACH_SIZE`] bytes. What it is given back
//!   beyond that returns to the standard allocator, so that a thread which is handed pieces
//!   by another (an order for a picture is written by one thread and let go of by another)
//!   does not pile them up.
//! - A piece keeps the size it was first asked for with, rounded up: growing something
//!   within that size moves nothing.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::UnsafeCell;
use std::ptr::null_mut;

/// The smallest piece, in bytes, and what every kept piece is aligned to.
pub const SMALLEST: usize = 16;
/// The largest piece a thread keeps, in bytes.
pub const LARGEST_KEPT: usize = 64 * 1024;
/// How many bytes of each size a thread keeps at most.
pub const KEPT_OF_EACH_SIZE: usize = 1024 * 1024;

/// How many sizes there are: 16, 32, 64, ... up to [`LARGEST_KEPT`].
const SIZES: usize = (LARGEST_KEPT.trailing_zeros() - SMALLEST.trailing_zeros() + 1) as usize;

/// The pieces of one size a thread has kept.
#[derive(Clone, Copy)]
struct Kept {
    /// The piece given back last. A kept piece holds the address of the one kept before it.
    first: *mut u8,
    count: usize,
}

const NOTHING_KEPT: Kept = Kept {
    first: null_mut(),
    count: 0,
};

thread_local! {
    /// What this thread has kept, size by size.
    static KEPT: UnsafeCell<[Kept; SIZES]> = const { UnsafeCell::new([NOTHING_KEPT; SIZES]) };
}

/// Which of the sizes a piece of this layout has: 0 for [`SMALLEST`], 1 for twice that, and
/// so on. `None`: it is larger than a thread keeps, or aligned more coarsely.
fn size_number(layout: &Layout) -> Option<usize> {
    if layout.align() > SMALLEST || layout.size() > LARGEST_KEPT {
        return None;
    }
    let rounded = layout.size().max(SMALLEST).next_power_of_two();
    Some((rounded.trailing_zeros() - SMALLEST.trailing_zeros()) as usize)
}

fn bytes_of(size_number: usize) -> usize {
    SMALLEST << size_number
}

/// How many pieces of this size a thread keeps at most. A shift and not a division: this
/// is worked out every time a piece is given back.
fn most_kept_of(size_number: usize) -> usize {
    KEPT_OF_EACH_SIZE >> (size_number as u32 + SMALLEST.trailing_zeros())
}

/// How a piece of this size is asked of the standard allocator, and given back to it.
fn layout_of(size_number: usize) -> Layout {
    Layout::from_size_align(bytes_of(size_number), SMALLEST).expect("a power of two")
}

/// The allocator: see the top of this file.
pub struct KeptByEachThread;

unsafe impl GlobalAlloc for KeptByEachThread {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let Some(number) = size_number(&layout) else {
            return System.alloc(layout);
        };
        // A thread that is ending has let go of what it kept: it asks the standard
        // allocator.
        let taken = KEPT.try_with(|kept| {
            let kept = &mut (*kept.get())[number];
            let piece = kept.first;
            if !piece.is_null() {
                kept.first = piece.cast::<*mut u8>().read();
                kept.count -= 1;
            }
            piece
        });
        match taken {
            Ok(piece) if !piece.is_null() => piece,
            _ => System.alloc(layout_of(number)),
        }
    }

    unsafe fn dealloc(&self, piece: *mut u8, layout: Layout) {
        let Some(number) = size_number(&layout) else {
            return System.dealloc(piece, layout);
        };
        let most = most_kept_of(number);
        let was_kept = KEPT.try_with(|kept| {
            let kept = &mut (*kept.get())[number];
            if kept.count >= most {
                return false;
            }
            piece.cast::<*mut u8>().write(kept.first);
            kept.first = piece;
            kept.count += 1;
            true
        });
        if was_kept != Ok(true) {
            System.dealloc(piece, layout_of(number));
        }
    }

    unsafe fn realloc(&self, piece: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_layout = Layout::from_size_align_unchecked(new_size, layout.align());
        let stays_in_its_size = match (size_number(&layout), size_number(&new_layout)) {
            (Some(old), Some(new)) => old == new,
            _ => false,
        };
        if stays_in_its_size {
            return piece;
        }
        let moved = self.alloc(new_layout);
        if !moved.is_null() {
            std::ptr::copy_nonoverlapping(piece, moved, layout.size().min(new_size));
            self.dealloc(piece, layout);
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(bytes: usize) -> Layout {
        Layout::from_size_align(bytes, 8).unwrap()
    }

    #[test]
    fn sizes_are_powers_of_two_from_the_smallest_to_the_largest_kept() {
        assert_eq!(size_number(&layout(1)), Some(0));
        assert_eq!(size_number(&layout(16)), Some(0));
        assert_eq!(size_number(&layout(17)), Some(1));
        assert_eq!(size_number(&layout(32)), Some(1));
        assert_eq!(size_number(&layout(LARGEST_KEPT)), Some(SIZES - 1));
        assert_eq!(size_number(&layout(LARGEST_KEPT + 1)), None);
        assert_eq!(bytes_of(SIZES - 1), LARGEST_KEPT);
        for number in 0..SIZES {
            assert_eq!(most_kept_of(number), KEPT_OF_EACH_SIZE / bytes_of(number));
        }
        // A piece aligned more coarsely than the kept ones is not kept.
        let coarse = Layout::from_size_align(64, 64).unwrap();
        assert_eq!(size_number(&coarse), None);
    }

    #[test]
    fn a_piece_given_back_is_the_next_one_taken_of_its_size() {
        let memory = KeptByEachThread;
        unsafe {
            let first = memory.alloc(layout(100));
            first.write_bytes(7, 100);
            memory.dealloc(first, layout(100));
            // 120 bytes round up to the same 128 as 100 did.
            let second = memory.alloc(layout(120));
            assert_eq!(second, first);
            // Another size is another piece.
            let other = memory.alloc(layout(300));
            assert_ne!(other, first);
            memory.dealloc(second, layout(120));
            memory.dealloc(other, layout(300));
        }
    }

    #[test]
    fn growing_within_its_size_moves_nothing_and_beyond_it_keeps_what_was_written() {
        let memory = KeptByEachThread;
        unsafe {
            let piece = memory.alloc(layout(40));
            for place in 0..40 {
                piece.add(place).write(place as u8);
            }
            let grown = memory.realloc(piece, layout(40), 60);
            assert_eq!(grown, piece);
            let moved = memory.realloc(grown, layout(60), 5000);
            assert_ne!(moved, piece);
            for place in 0..40 {
                assert_eq!(moved.add(place).read(), place as u8);
            }
            // Past the largest kept size it is the standard allocator's, and still whole.
            let large = memory.realloc(moved, layout(5000), 3 * LARGEST_KEPT);
            for place in 0..40 {
                assert_eq!(large.add(place).read(), place as u8);
            }
            memory.dealloc(large, layout(3 * LARGEST_KEPT));
        }
    }

    #[test]
    fn a_thread_keeps_no_more_of_a_size_than_its_limit() {
        // On a thread of its own, so that what the other tests keep does not count.
        let counted = std::thread::spawn(|| {
            let memory = KeptByEachThread;
            let bytes = LARGEST_KEPT;
            let most = most_kept_of(SIZES - 1);
            let pieces: Vec<*mut u8> = (0..most + 5)
                .map(|_| unsafe { memory.alloc(layout(bytes)) })
                .collect();
            for &piece in &pieces {
                unsafe { memory.dealloc(piece, layout(bytes)) };
            }
            KEPT.with(|kept| unsafe { (*kept.get())[SIZES - 1].count })
        })
        .join()
        .unwrap();
        assert_eq!(counted, KEPT_OF_EACH_SIZE / LARGEST_KEPT);
    }

    #[test]
    fn a_piece_taken_on_one_thread_may_be_given_back_on_another() {
        let memory = KeptByEachThread;
        let piece = unsafe { memory.alloc(layout(200)) } as usize;
        let taken_again = std::thread::spawn(move || {
            let memory = KeptByEachThread;
            unsafe {
                memory.dealloc(piece as *mut u8, layout(200));
                // It is this thread's now.
                let again = memory.alloc(layout(200)) as usize;
                memory.dealloc(again as *mut u8, layout(200));
                again
            }
        })
        .join()
        .unwrap();
        assert_eq!(taken_again, piece);
    }
}
