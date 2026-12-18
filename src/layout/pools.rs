use std::alloc::{self, Layout};
use std::cell::{Cell, RefCell};
use std::iter;
use std::ptr::NonNull;

use crate::hash::HashMap;

const BLOCK: usize = 64 * 1024;
const STEP: usize = 16;
const SMALL: usize = 256;
const CLASSES: usize = SMALL / STEP;
const FIRST: usize = size_of::<Block>().next_multiple_of(STEP);
const BLOCK_SHAPE: Layout = match Layout::from_size_align(BLOCK, BLOCK) {
    Ok(shape) => shape,
    Err(_) => panic!("a block is a layout"),
};

type Link = Cell<Option<NonNull<Block>>>;

#[repr(C)]
struct Block {
    free: Cell<Option<NonNull<u8>>>,
    fresh: Cell<usize>,
    held: Cell<usize>,
    size: usize,
    capacity: usize,
    orphaned: Cell<bool>,
    previous: Link,
    next: Link,
}

struct Pools {
    room: [Link; CLASSES],
    kept: [Link; CLASSES],
    full: Link,
}

thread_local! {
    static POOLS: Pools = const {
        Pools { room: [const { Cell::new(None) }; CLASSES], kept: [const { Cell::new(None) }; CLASSES], full: Cell::new(None) }
    };
    static SIZES: RefCell<HashMap<NonNull<u8>, Option<Layout>>> = RefCell::new(HashMap::default());
}

fn global(shape: Layout) -> NonNull<u8> {
    NonNull::new(unsafe { alloc::alloc(shape) }).unwrap_or_else(|| alloc::handle_alloc_error(shape))
}

const fn class(size: usize) -> usize {
    size / STEP - 1
}

pub(super) fn take(shape: Layout) -> NonNull<u8> {
    let size = shape.size().next_multiple_of(STEP);
    let taken = if size > SMALL {
        global(shape)
    } else {
        let taken = POOLS.try_with(|pools| {
            let room = &pools.room[class(size)];
            let at = room.get().unwrap_or_else(|| {
                let at = pools.kept[class(size)].take().unwrap_or_else(|| Block::new(size, false));
                link(room, at);
                at
            });
            let slot = Block::take(at);
            let block = unsafe { at.as_ref() };
            if block.held.get() == block.capacity {
                unlink(room, at);
                link(&pools.full, at);
            }
            slot
        });
        taken.unwrap_or_else(|_| Block::take(Block::new(size, true)))
    };
    if cfg!(debug_assertions) {
        let _gone = SIZES.try_with(|sizes| sizes.borrow_mut().insert(taken, Some(shape)));
    }
    taken
}

pub(super) unsafe fn give(object: NonNull<u8>, shape: Layout) {
    debug_assert!(
        SIZES
            .try_with(|sizes| sizes.borrow_mut().insert(object, None))
            .ok()
            .flatten()
            .is_none_or(|taken| taken == Some(shape)),
        "an object goes back once, at the size it was taken"
    );
    if shape.size() > SMALL {
        return unsafe { alloc::dealloc(object.as_ptr(), shape) };
    }
    let at = Block::of(object);
    let block = unsafe { at.as_ref() };
    debug_assert!(block.held.get() > 0, "a block is given back no more objects than it gave");
    unsafe { object.cast::<Option<NonNull<u8>>>().write(block.free.get()) };
    block.free.set(Some(object));
    let held = block.held.get() - 1;
    block.held.set(held);
    if held == 0 || held + 1 == block.capacity {
        settle(at);
    }
}

#[cold]
fn settle(at: NonNull<Block>) {
    let block = unsafe { at.as_ref() };
    if block.orphaned.get() {
        if block.held.get() == 0 {
            Block::release(at);
        }
        return;
    }
    POOLS.with(|pools| {
        let room = &pools.room[class(block.size)];
        if block.held.get() + 1 == block.capacity {
            unlink(&pools.full, at);
            link(room, at);
        }
        if block.held.get() == 0 {
            unlink(room, at);
            if let Some(kept) = pools.kept[class(block.size)].replace(Some(at)) {
                Block::release(kept);
            }
        }
    });
}

fn chain(list: &Link) -> impl Iterator<Item = NonNull<Block>> {
    iter::successors(list.get(), |at| unsafe { at.as_ref() }.next.get())
}

fn link(list: &Link, at: NonNull<Block>) {
    let block = unsafe { at.as_ref() };
    block.previous.set(None);
    block.next.set(list.replace(Some(at)));
    if let Some(next) = block.next.get() {
        unsafe { next.as_ref() }.previous.set(Some(at));
    }
}

fn unlink(list: &Link, at: NonNull<Block>) {
    let block = unsafe { at.as_ref() };
    let (previous, next) = (block.previous.get(), block.next.get());
    match previous {
        Some(previous) => unsafe { previous.as_ref() }.next.set(next),
        None => list.set(next),
    }
    if let Some(next) = next {
        unsafe { next.as_ref() }.previous.set(previous);
    }
}

impl Block {
    fn new(size: usize, orphaned: bool) -> NonNull<Self> {
        let at = global(BLOCK_SHAPE).cast::<Self>();
        let (free, fresh, held, orphaned) = (Cell::new(None), Cell::new(FIRST), Cell::new(0), Cell::new(orphaned));
        let (capacity, previous, next) = ((BLOCK - FIRST) / size, Cell::new(None), Cell::new(None));
        unsafe { at.write(Self { free, fresh, held, size, capacity, orphaned, previous, next }) };
        at
    }

    fn of(object: NonNull<u8>) -> NonNull<Self> {
        unsafe { object.byte_sub(object.addr().get() % BLOCK) }.cast()
    }

    fn take(at: NonNull<Self>) -> NonNull<u8> {
        let block = unsafe { at.as_ref() };
        let slot = if let Some(slot) = block.free.get() {
            block.free.set(unsafe { slot.cast::<Option<NonNull<u8>>>().read() });
            slot
        } else {
            let place = block.fresh.get();
            block.fresh.set(place + block.size);
            unsafe { at.cast::<u8>().byte_add(place) }
        };
        block.held.set(block.held.get() + 1);
        slot
    }

    fn release(at: NonNull<Self>) {
        unsafe { alloc::dealloc(at.as_ptr().cast(), BLOCK_SHAPE) };
    }
}

impl Drop for Pools {
    fn drop(&mut self) {
        for kept in &self.kept {
            if let Some(at) = kept.take() {
                Block::release(at);
            }
        }
        for at in self.room.iter().chain([&self.full]).flat_map(chain) {
            unsafe { at.as_ref() }.orphaned.set(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::Mutex;
    use std::thread;

    use super::{BLOCK, Block, FIRST, POOLS, chain, class};
    use crate::hash::HashSet;
    use crate::layout::Counted;
    use crate::layout::tests::Packed;
    use crate::value::{Cons, Value};
    use crate::{HostValue, Interpreter};

    const CELLS: usize = (BLOCK - FIRST) / 48;

    trait Shared<Proof> {
        const NEITHER: () = ();
    }

    impl<T: ?Sized> Shared<()> for T {}

    impl<T: ?Sized + Send> Shared<u8> for T {}

    impl<T: ?Sized + Sync> Shared<u16> for T {}

    const _: [(); 3] =
        [<Value as Shared<_>>::NEITHER, <HostValue as Shared<_>>::NEITHER, <Interpreter as Shared<_>>::NEITHER];

    struct Held(RefCell<Option<Counted<Cons>>>);

    static READ: Mutex<Vec<(bool, i64, i64)>> = Mutex::new(Vec::new());

    impl Drop for Held {
        fn drop(&mut self) {
            let Some(held) = self.0.take() else { return };
            let orphaned = unsafe { Block::of(held.object.cast()).as_ref() }.orphaned.get();
            let made = cell(10);
            if let (&Value::Integer(first), &Value::Integer(again), Ok(mut read)) =
                (&held.first, &made.first, READ.lock())
            {
                read.push((orphaned, first, again));
            }
        }
    }

    thread_local! {
        static BEFORE: Held = const { Held(RefCell::new(None)) };
        static AFTER: Held = const { Held(RefCell::new(None)) };
    }

    fn alone(test: fn()) {
        thread::spawn(test).join().expect("the test passes on a thread of its own");
    }

    fn cell(first: i64) -> Counted<Cons> {
        let Value::Cons(cell) = Value::cons(Value::Integer(first), Value::Empty, None) else { unreachable!("a cell") };
        cell
    }

    fn blocks(size: usize) -> (usize, usize, bool) {
        POOLS.with(|pools| {
            let full = chain(&pools.full).filter(|at| unsafe { at.as_ref() }.size == size).count();
            (chain(&pools.room[class(size)]).count(), full, pools.kept[class(size)].get().is_some())
        })
    }

    fn held() -> usize {
        POOLS.with(|pools| {
            let lists = pools.room.iter().chain([&pools.full]);
            lists.flat_map(chain).map(|at| unsafe { at.as_ref() }.held.get()).sum()
        })
    }

    #[test]
    fn an_object_of_at_most_256_bytes_takes_a_slot_of_its_16_byte_class_in_a_64_kib_block_and_a_larger_one_none() {
        alone(|| {
            let cells = (0..=CELLS).map(|_| cell(0)).collect::<Vec<_>>();
            let places = cells.iter().map(|cell| cell.object.addr().get()).collect::<Vec<_>>();
            assert!(places.iter().all(|place| (place % BLOCK - FIRST).is_multiple_of(48)));
            assert_eq!(places.iter().map(|place| place - place % BLOCK).collect::<HashSet<_>>().len(), 2);
            assert_eq!((blocks(48), held()), ((1, 1, false), CELLS + 1));
            let small = Counted::made(Packed, [], &[0; 240]);
            assert_eq!((blocks(256), held()), ((1, 0, false), CELLS + 2));
            let large = Counted::made(Packed, [], &[0; 241]);
            assert_eq!(held(), CELLS + 2);
            drop((small, large));
        });
    }

    #[test]
    fn a_block_goes_back_once_it_empties_and_each_class_keeps_one_empty_block() {
        alone(|| {
            let cells = (0..=2 * CELLS).map(|_| cell(0)).collect::<Vec<_>>();
            assert_eq!(blocks(48), (1, 2, false));
            drop(cells);
            assert_eq!((blocks(48), held()), ((0, 0, true), 0));
            let kept = POOLS.with(|pools| pools.kept[class(48)].get());
            let again = cell(0);
            assert_eq!((blocks(48), Some(Block::of(again.object.cast()))), ((1, 0, false), kept));
        });
    }

    #[test]
    #[cfg(debug_assertions)]
    fn a_debug_build_fails_an_object_going_back_at_another_size_or_a_second_time_and_leaves_one_its_table_never_saw() {
        use std::alloc::Layout;
        use std::panic;

        use super::{SIZES, give, take};

        let shape = |size| Layout::from_size_align(size, 8).expect("a shape");
        let refused = |object, shape| {
            let failed = panic::catch_unwind(|| unsafe { give(object, shape) }).err();
            failed.and_then(|failed| failed.downcast_ref::<&str>().copied())
        };
        for size in [48, 512] {
            assert_eq!(
                refused(take(shape(size)), shape(size + 16)),
                Some("an object goes back once, at the size it was taken")
            );
            let object = take(shape(size));
            unsafe { give(object, shape(size)) };
            assert_eq!(refused(object, shape(size)), Some("an object goes back once, at the size it was taken"));
            let unseen = take(shape(size));
            SIZES.with_borrow_mut(|sizes| sizes.remove(&unseen));
            assert_eq!(refused(unseen, shape(size)), None);
            assert_eq!(refused(unseen, shape(size)), Some("an object goes back once, at the size it was taken"));
        }
    }

    #[test]
    fn a_value_a_thread_local_holds_past_its_threads_pools_closing_stays_whole_and_one_made_then_is_whole_too() {
        alone(|| {
            BEFORE.with(|_| ());
            let first = cell(1);
            AFTER.with(|held| held.0.replace(Some(cell(2))));
            BEFORE.with(|held| held.0.replace(Some(first)));
        });
        let mut read = READ.lock().expect("each held value was read").clone();
        read.sort_by_key(|&(_, first, _)| first);
        assert!(read.iter().any(|&(orphaned, ..)| orphaned));
        assert_eq!(read.iter().map(|&(_, first, made)| (first, made)).collect::<Vec<_>>(), [(1, 10), (2, 10)]);
    }
}
