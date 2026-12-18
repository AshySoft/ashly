use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::mem::{ManuallyDrop, offset_of};
use std::ops::Deref;
use std::ptr::{self, NonNull};

use num_bigint::BigInt;

use crate::hash::HashSet;
use crate::methods::SITE_KINDS;
use crate::net::Handle;
use crate::process::Process;
use crate::record::Record;
use crate::stamps::{Contents, Stamped};
use crate::value::{Cons, Function, Name, Value};

const STUCK: u32 = u32::MAX;

#[derive(PartialEq, Debug)]
#[repr(u8)]
pub(crate) enum Kind {
    Big,
    Symbol,
    Cons,
    Table,
    Vector,
    Record,
    String,
    Function,
    Handle,
    Process,
    Cell,
}

pub(crate) trait Heap {
    const KIND: Kind;
}

#[repr(C)]
struct Header {
    kind: Kind,
    flags: Cell<u8>,
    count: Cell<u32>,
}

const _: () = assert!(size_of::<Header>() == 8 && offset_of!(Header, flags) == 1 && offset_of!(Header, count) == 4);

#[repr(C)]
struct Object<T> {
    header: Header,
    body: T,
}

pub(crate) struct Counted<T: Heap> {
    object: NonNull<Object<T>>,
    owns: PhantomData<Object<T>>,
}

#[derive(Clone, Copy)]
pub(crate) enum List {
    Candidates,
    Noted,
}

thread_local! {
    static LISTED: RefCell<[HashSet<NonNull<Header>>; 2]> = RefCell::new([HashSet::default(), HashSet::default()]);
}

#[derive(Default)]
pub(crate) struct Site {
    version: (u64, u64),
    kinds: [u64; SITE_KINDS],
    function: Option<NonNull<Object<Function>>>,
}

impl Heap for BigInt {
    const KIND: Kind = Kind::Big;
}

impl Heap for Name {
    const KIND: Kind = Kind::Symbol;
}

impl Heap for Cons {
    const KIND: Kind = Kind::Cons;
}

impl<T: Contents> Heap for Stamped<T> {
    const KIND: Kind = T::KIND;
}

impl Heap for Record {
    const KIND: Kind = Kind::Record;
}

impl Heap for Function {
    const KIND: Kind = Kind::Function;
}

impl Heap for Handle {
    const KIND: Kind = Kind::Handle;
}

impl Heap for Process {
    const KIND: Kind = Kind::Process;
}

impl Heap for RefCell<Value> {
    const KIND: Kind = Kind::Cell;
}

impl List {
    fn flag(self) -> u8 {
        1 << self as u8
    }
}

impl<T: Heap> Counted<T> {
    pub(crate) fn new(body: T) -> Self {
        const { assert!(align_of::<T>() <= 8, "a body starts at byte 8, right after its header") };
        let header = Header { kind: T::KIND, flags: Cell::new(0), count: Cell::new(1) };
        Self { object: NonNull::from(Box::leak(Box::new(Object { header, body }))), owns: PhantomData }
    }

    unsafe fn shared(object: NonNull<Object<T>>) -> Self {
        Self::clone(&ManuallyDrop::new(Self { object, owns: PhantomData }))
    }

    fn header(&self) -> &Header {
        let header = unsafe { &(*self.object.as_ptr()).header };
        debug_assert_eq!(header.kind, T::KIND, "an object is read as the kind it was made");
        debug_assert!(header.count.get() > 0, "an object is read only while it is held");
        header
    }

    pub(crate) fn count(this: &Self) -> u32 {
        this.header().count.get()
    }

    pub(crate) fn ptr_eq(this: &Self, other: &Self) -> bool {
        this.object == other.object
    }

    pub(crate) fn as_ptr(this: &Self) -> *const T {
        ptr::from_ref(&**this)
    }

    pub(crate) fn get_mut(this: &mut Self) -> Option<&mut T> {
        (Self::count(this) == 1).then(|| unsafe { &mut (*this.object.as_ptr()).body })
    }

    pub(crate) fn make_mut(this: &mut Self) -> &mut T
    where
        T: Clone,
    {
        if Self::count(this) != 1 {
            *this = Self::new(T::clone(this));
        }
        unsafe { &mut (*this.object.as_ptr()).body }
    }

    pub(crate) fn into_inner(this: Self) -> Option<T> {
        if Self::count(&this) != 1 {
            return None;
        }
        let this = ManuallyDrop::new(this);
        let Object { header, body } = *unsafe { Box::from_raw(this.object.as_ptr()) };
        leave(&header, this.object.cast());
        Some(body)
    }

    pub(crate) fn list(this: &Self, list: List) {
        let flags = &this.header().flags;
        if flags.get() & list.flag() == 0 {
            flags.set(flags.get() | list.flag());
            LISTED.with_borrow_mut(|listed| listed[list as usize].insert(this.object.cast()));
        }
    }

    pub(crate) fn is_listed(this: &Self, list: List) -> bool {
        this.header().flags.get() & list.flag() != 0
    }

    #[inline(never)]
    fn free(&self) {
        let header = self.header();
        header.count.set(0);
        leave(header, self.object.cast());
        drop(unsafe { Box::from_raw(self.object.as_ptr()) });
    }
}

impl<T: Heap> Clone for Counted<T> {
    #[inline]
    fn clone(&self) -> Self {
        let count = &self.header().count;
        count.set(count.get().saturating_add(1));
        Self { object: self.object, owns: PhantomData }
    }
}

impl<T: Heap> Drop for Counted<T> {
    #[inline]
    fn drop(&mut self) {
        let count = &self.header().count;
        match count.get() {
            1 => self.free(),
            STUCK => {}
            held => count.set(held - 1),
        }
    }
}

impl<T: Heap> Deref for Counted<T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        self.header();
        unsafe { &(*self.object.as_ptr()).body }
    }
}

fn leave(header: &Header, object: NonNull<Header>) {
    let flags = header.flags.get();
    if flags != 0 {
        let _gone = LISTED.try_with(|listed| {
            let mut listed = listed.borrow_mut();
            for list in [List::Candidates, List::Noted] {
                if flags & list.flag() != 0 {
                    listed[list as usize].remove(&object);
                }
            }
        });
    }
}

pub(crate) fn listed<T: Heap>(list: List) -> Vec<Counted<T>> {
    LISTED.with_borrow(|listed| {
        let of_kind = listed[list as usize].iter().filter(|header| unsafe { header.as_ref() }.kind == T::KIND);
        of_kind.map(|header| unsafe { Counted::shared(header.cast()) }).collect()
    })
}

impl Site {
    pub(crate) fn chosen(
        &self,
        version: (u64, u64),
        sits: impl FnOnce(&[u64; SITE_KINDS]) -> bool,
    ) -> Option<Counted<Function>> {
        if self.version != version || !sits(&self.kinds) {
            return None;
        }
        self.function.map(|function| unsafe { Counted::shared(function) })
    }

    pub(crate) fn note(&mut self, version: (u64, u64), kinds: [u64; SITE_KINDS], function: &Counted<Function>) {
        *self = Self { version, kinds, function: Some(function.object) };
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::{Counted, Kind, List, STUCK, Site, listed};
    use crate::value::{Function, Symbol, Value};

    fn cell(value: Value) -> Counted<RefCell<Value>> {
        Counted::new(RefCell::new(value))
    }

    #[test]
    fn a_value_points_at_its_objects_header_its_kind_in_byte_0_and_its_count_in_bytes_4_to_7() {
        let list = Value::list(&[Value::Integer(1)]);
        let Value::Cons(held) = &list else { panic!("a list") };
        let shared = Counted::clone(held);
        let payload = unsafe { (&raw const list).cast::<usize>().add(1).read() };
        let header = shared.object.as_ptr().cast::<u8>();
        assert_eq!(payload, header.addr());
        let (kind, count) = unsafe { (header.read(), header.add(4).cast::<u32>().read()) };
        assert_eq!((kind, count), (Kind::Cons as u8, 2));
    }

    #[test]
    fn a_count_reaching_its_largest_value_leaves_its_object_alive_for_good() {
        let Value::Cons(inner) = Value::list(&[Value::Integer(1)]) else { panic!("a list") };
        let outer = cell(Value::Cons(Counted::clone(&inner)));
        outer.header().count.set(STUCK - 1);
        let copies = [Counted::clone(&outer), Counted::clone(&outer)];
        assert_eq!(Counted::count(&outer), STUCK);
        drop(copies);
        drop(outer);
        assert_eq!(Counted::count(&inner), 2);
    }

    #[test]
    fn an_object_in_a_list_leaves_it_as_it_is_freed_however_it_is_freed() {
        let held = || listed::<RefCell<Value>>(List::Candidates).len();
        let (before, first, second) = (held(), cell(Value::Empty), cell(Value::Empty));
        for listed in [&first, &second, &first] {
            Counted::list(listed, List::Candidates);
        }
        assert_eq!(held(), before + 2);
        assert!(Counted::is_listed(&first, List::Candidates) && !Counted::is_listed(&first, List::Noted));
        drop(first);
        assert_eq!(held(), before + 1);
        assert!(Counted::into_inner(second).is_some());
        assert_eq!(held(), before);
    }

    #[test]
    fn a_site_holds_its_function_uncounted_and_hands_it_back_only_at_the_version_it_noted() {
        let function = Counted::new(Function::object(Symbol::fresh("f"), 0));
        let mut site = Site::default();
        site.note((1, 2), [3; 4], &function);
        assert_eq!(Counted::count(&function), 1);
        assert!(site.chosen((1, 3), |_| true).is_none());
        assert!(site.chosen((1, 2), |kinds| *kinds != [3; 4]).is_none());
        let chosen = site.chosen((1, 2), |kinds| *kinds == [3; 4]).expect("the noted function");
        assert!(Counted::ptr_eq(&chosen, &function));
        assert_eq!(Counted::count(&function), 2);
    }
}
