//! Host scratchpad stack: the console's 1 KiB scratchpad has no host
//! equivalent, so `run` just calls the closure on the normal stack.

#[derive(Clone, Copy, Debug)]
pub struct Region {
    start: usize,
    end: usize,
}

impl Region {
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
    pub const fn len(self) -> usize {
        self.end - self.start
    }
}

pub const fn assert_disjoint(_regions: &[Region]) {}

pub struct ScratchpadStack<const START: usize, const END: usize>;

impl<const START: usize, const END: usize> ScratchpadStack<START, END> {
    pub const REGION: Region = Region::new(START, END);
    pub const BUDGET: usize = END.saturating_sub(START);

    #[inline(always)]
    pub unsafe fn run<R, F: FnOnce() -> R>(f: F) -> R {
        f()
    }
}
