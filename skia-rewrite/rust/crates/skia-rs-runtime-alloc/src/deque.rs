//! Pure-Rust block sizing, chunk boundary math, and reference state machine for `SkDeque`.
//!
//! Ports the algorithmic core of `src/core/SkDeque.cpp`.

/// Returns `true` if caller-provided initial storage of `storage_size` bytes can hold
/// a `Block` header plus at least one element of `elem_size` bytes.
#[inline]
pub const fn deque_initial_storage_fits(
    storage_size: usize,
    block_header_size: usize,
    elem_size: usize,
) -> bool {
    match block_header_size.checked_add(elem_size) {
        Some(min_size) => storage_size >= min_size,
        None => false,
    }
}

/// Computes `block_header_size + alloc_count * elem_size` with overflow checking.
#[inline]
pub const fn deque_block_alloc_size(
    block_header_size: usize,
    alloc_count: i32,
    elem_size: usize,
) -> Option<usize> {
    if alloc_count <= 0 {
        return None;
    }
    match (alloc_count as usize).checked_mul(elem_size) {
        Some(payload) => block_header_size.checked_add(payload),
        None => None,
    }
}

/// Outcome of attempting to push into the front/back chunk of an `SkDeque`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DequePushStep {
    /// Chunk was empty (`cur_begin == 0`): initialize `begin` and `end`.
    InitChunk { begin: usize, end: usize },
    /// Room available in current chunk: update `begin` (front) or `end` (back), returning `elem`.
    InPlace {
        new_begin: usize,
        new_end: usize,
        elem: usize,
    },
    /// Chunk is full: caller must allocate and link a new chunk, then initialize it.
    NeedNewBlock,
}

/// Plans `SkDeque::push_front` on a block spanning `[block_start, block_stop)`.
#[inline]
pub const fn deque_push_front_step(
    block_start: usize,
    block_stop: usize,
    cur_begin: usize,
    cur_end: usize,
    elem_size: usize,
) -> DequePushStep {
    if cur_begin == 0 {
        let begin = block_stop - elem_size;
        DequePushStep::InitChunk {
            begin,
            end: block_stop,
        }
    } else if cur_begin - block_start < elem_size {
        DequePushStep::NeedNewBlock
    } else {
        let begin = cur_begin - elem_size;
        DequePushStep::InPlace {
            new_begin: begin,
            new_end: cur_end,
            elem: begin,
        }
    }
}

/// Plans `SkDeque::push_back` on a block spanning `[block_start, block_stop)`.
#[inline]
pub const fn deque_push_back_step(
    block_start: usize,
    block_stop: usize,
    cur_begin: usize,
    cur_end: usize,
    elem_size: usize,
) -> DequePushStep {
    if cur_begin == 0 {
        let end = block_start + elem_size;
        DequePushStep::InitChunk {
            begin: block_start,
            end,
        }
    } else if block_stop - cur_end < elem_size {
        DequePushStep::NeedNewBlock
    } else {
        let end = cur_end + elem_size;
        DequePushStep::InPlace {
            new_begin: cur_begin,
            new_end: end,
            elem: cur_end,
        }
    }
}

/// Outcome of popping one element from a non-empty chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DequePopStep {
    /// Chunk still has remaining elements; updated boundary and new front/back element address.
    NonEmpty {
        new_boundary: usize,
        new_edge_elem: usize,
    },
    /// Chunk became empty (`begin = end = 0`).
    BecameEmpty,
}

/// Plans `SkDeque::pop_front` on a non-empty front chunk `[cur_begin, cur_end)`.
#[inline]
pub const fn deque_pop_front_step(
    cur_begin: usize,
    cur_end: usize,
    elem_size: usize,
) -> DequePopStep {
    let next_begin = cur_begin + elem_size;
    if next_begin < cur_end {
        DequePopStep::NonEmpty {
            new_boundary: next_begin,
            new_edge_elem: next_begin,
        }
    } else {
        DequePopStep::BecameEmpty
    }
}

/// Plans `SkDeque::pop_back` on a non-empty back chunk `[cur_begin, cur_end)`.
#[inline]
pub const fn deque_pop_back_step(
    cur_begin: usize,
    cur_end: usize,
    elem_size: usize,
) -> DequePopStep {
    let next_end = cur_end - elem_size;
    if next_end > cur_begin {
        DequePopStep::NonEmpty {
            new_boundary: next_end,
            new_edge_elem: next_end - elem_size,
        }
    } else {
        DequePopStep::BecameEmpty
    }
}

/// Advances an iterator position forward by one element within `[block_begin, block_end)`.
/// Returns `None` if the current block is exhausted.
#[inline]
pub const fn deque_iter_next_step(pos: usize, block_end: usize, elem_size: usize) -> Option<usize> {
    let next = pos + elem_size;
    if next == block_end {
        None
    } else {
        Some(next)
    }
}

/// Advances an iterator position backward by one element within `[block_begin, block_end)`.
/// Returns `None` if the current block is exhausted.
#[inline]
pub const fn deque_iter_prev_step(
    pos: usize,
    block_begin: usize,
    elem_size: usize,
) -> Option<usize> {
    if pos <= block_begin {
        None
    } else {
        Some(pos - elem_size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Safe pure-Rust chunked deque mirroring `SkDeque`'s exact lingering-empty-block semantics
    /// to verify every transition in `deque_*_step`.
    struct SafeChunkedDeque {
        blocks: Vec<Chunk>,
        elem_size: usize,
        alloc_count: usize,
        count: usize,
    }

    struct Chunk {
        data: Vec<i32>,
        begin: Option<usize>,
        end: Option<usize>,
    }

    impl Chunk {
        fn new(cap: usize) -> Self {
            Self {
                data: vec![0; cap],
                begin: None,
                end: None,
            }
        }
    }

    impl SafeChunkedDeque {
        fn new(alloc_count: usize) -> Self {
            Self {
                blocks: Vec::new(),
                elem_size: 4,
                alloc_count,
                count: 0,
            }
        }

        fn push_front(&mut self, val: i32) {
            self.count += 1;
            if self.blocks.is_empty() {
                self.blocks.push(Chunk::new(self.alloc_count));
            }
            let stop = self.alloc_count * self.elem_size;
            let step = {
                let first = &self.blocks[0];
                let cb = first.begin.map_or(0, |b| 1000 + b * self.elem_size);
                let ce = first.end.map_or(0, |e| 1000 + e * self.elem_size);
                deque_push_front_step(1000, 1000 + stop, cb, ce, self.elem_size)
            };
            match step {
                DequePushStep::InitChunk { begin, end } => {
                    let b = (begin - 1000) / self.elem_size;
                    let e = (end - 1000) / self.elem_size;
                    let first = &mut self.blocks[0];
                    first.begin = Some(b);
                    first.end = Some(e);
                    first.data[b] = val;
                }
                DequePushStep::InPlace { new_begin, .. } => {
                    let b = (new_begin - 1000) / self.elem_size;
                    let first = &mut self.blocks[0];
                    first.begin = Some(b);
                    first.data[b] = val;
                }
                DequePushStep::NeedNewBlock => {
                    let mut c = Chunk::new(self.alloc_count);
                    let b = self.alloc_count - 1;
                    c.begin = Some(b);
                    c.end = Some(self.alloc_count);
                    c.data[b] = val;
                    self.blocks.insert(0, c);
                }
            }
        }

        fn push_back(&mut self, val: i32) {
            self.count += 1;
            if self.blocks.is_empty() {
                self.blocks.push(Chunk::new(self.alloc_count));
            }
            let stop = self.alloc_count * self.elem_size;
            let step = {
                let last = self.blocks.last().unwrap();
                let cb = last.begin.map_or(0, |b| 1000 + b * self.elem_size);
                let ce = last.end.map_or(0, |e| 1000 + e * self.elem_size);
                deque_push_back_step(1000, 1000 + stop, cb, ce, self.elem_size)
            };
            match step {
                DequePushStep::InitChunk { begin, end } => {
                    let b = (begin - 1000) / self.elem_size;
                    let e = (end - 1000) / self.elem_size;
                    let last = self.blocks.last_mut().unwrap();
                    last.begin = Some(b);
                    last.end = Some(e);
                    last.data[b] = val;
                }
                DequePushStep::InPlace { new_end, elem, .. } => {
                    let e = (new_end - 1000) / self.elem_size;
                    let idx = (elem - 1000) / self.elem_size;
                    let last = self.blocks.last_mut().unwrap();
                    last.end = Some(e);
                    last.data[idx] = val;
                }
                DequePushStep::NeedNewBlock => {
                    let mut c = Chunk::new(self.alloc_count);
                    c.begin = Some(0);
                    c.end = Some(1);
                    c.data[0] = val;
                    self.blocks.push(c);
                }
            }
        }

        fn pop_front(&mut self) {
            assert!(self.count > 0);
            self.count -= 1;
            if self.blocks[0].begin.is_none() {
                self.blocks.remove(0);
            }
            let first = &mut self.blocks[0];
            let cb = 1000 + first.begin.unwrap() * self.elem_size;
            let ce = 1000 + first.end.unwrap() * self.elem_size;
            match deque_pop_front_step(cb, ce, self.elem_size) {
                DequePopStep::NonEmpty { new_boundary, .. } => {
                    first.begin = Some((new_boundary - 1000) / self.elem_size);
                }
                DequePopStep::BecameEmpty => {
                    first.begin = None;
                    first.end = None;
                }
            }
        }

        fn pop_back(&mut self) {
            assert!(self.count > 0);
            self.count -= 1;
            if self.blocks.last().unwrap().end.is_none() {
                self.blocks.pop();
            }
            let last = self.blocks.last_mut().unwrap();
            let cb = 1000 + last.begin.unwrap() * self.elem_size;
            let ce = 1000 + last.end.unwrap() * self.elem_size;
            match deque_pop_back_step(cb, ce, self.elem_size) {
                DequePopStep::NonEmpty { new_boundary, .. } => {
                    last.end = Some((new_boundary - 1000) / self.elem_size);
                }
                DequePopStep::BecameEmpty => {
                    last.begin = None;
                    last.end = None;
                }
            }
        }

        fn to_vec(&self) -> Vec<i32> {
            let mut out = Vec::new();
            for b in &self.blocks {
                if let (Some(s), Some(e)) = (b.begin, b.end) {
                    out.extend_from_slice(&b.data[s..e]);
                }
            }
            out
        }
    }

    #[test]
    fn storage_and_alloc_size_checks() {
        assert!(!deque_initial_storage_fits(40, 40, 4));
        assert!(!deque_initial_storage_fits(43, 40, 4));
        assert!(deque_initial_storage_fits(44, 40, 4));
        assert!(!deque_initial_storage_fits(100, usize::MAX, 4));

        assert_eq!(deque_block_alloc_size(40, 10, 4), Some(80));
        assert_eq!(deque_block_alloc_size(40, 0, 4), None);
        assert_eq!(deque_block_alloc_size(40, -1, 4), None);
        assert_eq!(deque_block_alloc_size(40, 2, usize::MAX), None);
    }

    #[test]
    fn deque_mirrors_skia_deque_test_alloc1_and_alloc10() {
        for alloc_count in [1usize, 3, 10] {
            let mut deq = SafeChunkedDeque::new(alloc_count);
            for i in 1..=10 {
                deq.push_front(i);
            }
            assert_eq!(deq.to_vec(), vec![10, 9, 8, 7, 6, 5, 4, 3, 2, 1]);

            for _ in 0..5 {
                deq.pop_front();
            }
            assert_eq!(deq.to_vec(), vec![5, 4, 3, 2, 1]);

            for _ in 0..5 {
                deq.pop_front();
            }
            assert_eq!(deq.count, 0);
            assert_eq!(deq.blocks.len(), 1); // lingering empty block

            for i in (1..=10).rev() {
                deq.push_back(i);
            }
            assert_eq!(deq.to_vec(), vec![10, 9, 8, 7, 6, 5, 4, 3, 2, 1]);

            for _ in 0..5 {
                deq.pop_back();
            }
            assert_eq!(deq.to_vec(), vec![10, 9, 8, 7, 6]);

            for _ in 0..5 {
                deq.pop_back();
            }
            assert_eq!(deq.count, 0);
            assert_eq!(deq.blocks.len(), 1);

            deq.push_front(5);
            deq.push_back(4);
            deq.push_front(6);
            deq.push_back(3);
            deq.push_front(7);
            deq.push_back(2);
            deq.push_front(8);
            deq.push_back(1);
            assert_eq!(deq.to_vec(), vec![8, 7, 6, 5, 4, 3, 2, 1]);
        }
    }

    #[test]
    fn iter_step_bounds() {
        assert_eq!(deque_iter_next_step(100, 108, 4), Some(104));
        assert_eq!(deque_iter_next_step(104, 108, 4), None);

        assert_eq!(deque_iter_prev_step(104, 100, 4), Some(100));
        assert_eq!(deque_iter_prev_step(100, 100, 4), None);
    }
}
