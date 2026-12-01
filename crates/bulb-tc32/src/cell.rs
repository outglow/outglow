use core::cell::UnsafeCell;
use core::mem::MaybeUninit;

#[repr(transparent)]
pub struct Shared<T>(UnsafeCell<T>);

unsafe impl<T: Copy> Sync for Shared<T> {}

impl<T: Copy> Shared<T> {
    pub const fn new(v: T) -> Self {
        Shared(UnsafeCell::new(v))
    }

    #[inline(always)]
    pub fn get(&self) -> T {
        #[cfg(test)]
        crate::sim::touch();
        unsafe { self.0.get().read_volatile() }
    }

    #[inline(always)]
    pub fn set(&'static self, v: T) {
        #[cfg(test)]
        self.keep();
        unsafe { self.0.get().write_volatile(v) }
    }

    #[inline(always)]
    pub fn update(&'static self, f: impl FnOnce(T) -> T) {
        self.set(f(self.get()));
    }

    #[cfg(test)]
    fn keep(&'static self) {
        crate::sim::keep(self.0.get() as usize, || {
            let old = unsafe { self.0.get().read_volatile() };
            Box::new(move || unsafe { self.0.get().write_volatile(old) })
        });
    }
}

impl<T: Copy, const N: usize> Shared<[T; N]> {
    #[inline(always)]
    pub fn at(&self, i: usize) -> Option<T> {
        #[cfg(test)]
        crate::sim::touch();
        if i < N {
            Some(unsafe { (self.0.get() as *const T).add(i).read_volatile() })
        } else {
            None
        }
    }

    #[inline(always)]
    #[cfg_attr(not(feature = "ble"), allow(dead_code))]
    pub fn set_at(&'static self, i: usize, v: T) {
        #[cfg(test)]
        self.keep();
        if i < N {
            unsafe { (self.0.get() as *mut T).add(i).write_volatile(v) }
        }
    }
}

#[repr(C, align(4))]
pub struct SharedBuf<const N: usize>(UnsafeCell<[u8; N]>);

unsafe impl<const N: usize> Sync for SharedBuf<N> {}

impl<const N: usize> SharedBuf<N> {
    pub const fn new(init: [u8; N]) -> Self {
        SharedBuf(UnsafeCell::new(init))
    }

    #[inline(always)]
    pub fn read(&self, i: usize) -> u8 {
        #[cfg(test)]
        crate::sim::touch();
        if i < N {
            unsafe { (self.0.get() as *const u8).add(i).read_volatile() }
        } else {
            0
        }
    }

    #[inline(always)]
    pub fn write(&'static self, i: usize, v: u8) {
        #[cfg(test)]
        self.keep();
        if i < N {
            unsafe { (self.0.get() as *mut u8).add(i).write_volatile(v) }
        }
    }

    #[inline(always)]
    pub fn read32(&self, i: usize) -> u32 {
        #[cfg(test)]
        crate::sim::touch();
        if i.is_multiple_of(4) && i + 4 <= N {
            unsafe { ((self.0.get() as *const u8).add(i) as *const u32).read_volatile() }
        } else {
            0
        }
    }

    #[inline(always)]
    pub fn write32(&'static self, i: usize, v: u32) {
        #[cfg(test)]
        self.keep();
        if i.is_multiple_of(4) && i + 4 <= N {
            unsafe { ((self.0.get() as *mut u8).add(i) as *mut u32).write_volatile(v) }
        }
    }

    #[inline(always)]
    pub fn copy_from(&'static self, at: usize, src: &[u8]) {
        for (i, b) in src.iter().enumerate() {
            self.write(at + i, *b);
        }
    }

    #[inline(always)]
    pub fn copy_to(&self, at: usize, dst: &mut [u8]) {
        for (i, b) in dst.iter_mut().enumerate() {
            *b = self.read(at + i);
        }
    }

    #[inline(always)]
    pub fn addr(&self) -> usize {
        self.0.get() as usize
    }

    #[cfg(test)]
    fn keep(&'static self) {
        crate::sim::keep(self.addr(), || {
            let old = unsafe { self.0.get().read_volatile() };
            Box::new(move || unsafe { self.0.get().write_volatile(old) })
        });
    }
}

pub struct TakeOnce<T> {
    taken: Shared<bool>,
    value: UnsafeCell<MaybeUninit<T>>,
}

unsafe impl<T> Sync for TakeOnce<T> {}

impl<T> TakeOnce<T> {
    pub const fn new() -> Self {
        TakeOnce { taken: Shared::new(false), value: UnsafeCell::new(MaybeUninit::uninit()) }
    }

    #[inline(always)]
    pub fn take_with(&'static self, f: impl FnOnce() -> T) -> Option<&'static mut T> {
        if self.taken.get() {
            return None;
        }
        self.taken.set(true);
        Some(unsafe { (*self.value.get()).write(f()) })
    }

    #[inline(always)]
    #[cfg_attr(not(any(test, feature = "sensor")), allow(dead_code))]
    pub fn kept(&'static self) -> Option<&'static mut T> {
        if !self.taken.get() {
            return None;
        }
        Some(unsafe { (*self.value.get()).assume_init_mut() })
    }

    #[cfg(test)]
    pub fn release(&'static self) {
        self.taken.set(false);
    }
}

#[cfg(test)]
#[path = "tests/cell.rs"]
mod tests;
