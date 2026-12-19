mod pools;

use std::alloc::Layout;
use std::any::TypeId;
use std::cell::{Cell, RefCell, UnsafeCell};
use std::ffi::OsStr;
use std::fmt::{self, Debug, Display, Formatter};
use std::marker::PhantomData;
use std::mem::{self, ManuallyDrop, offset_of};
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{slice, str, vec};

use crate::hash::HashMap;
use crate::methods::SITE_KINDS;
use crate::value::Function;

const STUCK: u32 = u32::MAX;
const WRITING: u32 = u32::MAX;
const SHORT: usize = 14;
const LISTS: u8 = List::Candidates.flag() | List::Noted.flag();
const SITED: u8 = 1 << 2;
const PART: u8 = 1 << 3;
const KIND_FLAGS: u32 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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
    Code,
    Env,
    Members,
    Signature,
    Tag,
    Type,
    Constructor,
    Storage,
    Branch,
    Leaf,
    ByteBranch,
    ByteLeaf,
    Records,
    Methods,
    Index,
}

pub(crate) trait Heap: Sized {
    const KIND: Kind;
    const BYTES: bool = false;
    const TEXT: bool = false;
    const ONE_PART: bool = false;
    type Part;

    fn freeing(&mut self, _parts: &mut [Self::Part]) {}
}

#[repr(C)]
struct Header {
    kind: Kind,
    flags: Cell<u8>,
    count: Cell<u32>,
}

const _: () = assert!(size_of::<Header>() == 8 && offset_of!(Header, flags) == 1 && offset_of!(Header, count) == 4);

pub(crate) const COUNT: usize = offset_of!(Header, count);

#[repr(transparent)]
pub(crate) struct Counted<T: Heap> {
    object: NonNull<Header>,
    owns: PhantomData<T>,
}

#[derive(Clone, Copy)]
pub(crate) enum List {
    Candidates,
    Noted,
}

thread_local! {
    static LISTED: RefCell<[HashMap<NonNull<Header>, TypeId>; 2]> = RefCell::new([HashMap::default(), HashMap::default()]);
    static FREED: Cell<u64> = Cell::new(drawn());
}

static DRAWN: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Site {
    version: [u64; 2],
    freed: u64,
    kinds: [u64; SITE_KINDS],
    function: Option<NonNull<Header>>,
}

#[repr(C)]
pub(crate) struct Array<T> {
    length: usize,
    capacity: usize,
    pointer: NonNull<T>,
    owns: PhantomData<T>,
}

pub(crate) struct Editing<'a, T> {
    array: &'a mut Array<T>,
    held: Vec<T>,
}

#[derive(Clone, Default)]
#[repr(transparent)]
pub(crate) struct Words(Array<u8>);

pub(crate) struct Writing<'a> {
    words: &'a mut Words,
    held: String,
}

#[repr(transparent)]
pub(crate) struct Filename(Array<u8>);

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Short {
    length: u8,
    bytes: [u8; SHORT],
}

#[derive(Clone, Copy, Default)]
#[repr(u8)]
pub(crate) enum Maybe<T> {
    #[default]
    Nothing,
    Just(T),
}

#[repr(C)]
pub(crate) struct Lent<T, B = ()> {
    pub(crate) beside: B,
    mark: Cell<u32>,
    value: UnsafeCell<T>,
}

pub struct Ref<'a, T: ?Sized> {
    value: NonNull<T>,
    mark: Option<&'a Cell<u32>>,
}

pub(crate) struct RefMut<'a, T: ?Sized> {
    value: NonNull<T>,
    mark: &'a Cell<u32>,
    lent: PhantomData<&'a mut T>,
}

struct Filling<T: Heap> {
    object: NonNull<Header>,
    parts: usize,
    bytes: usize,
    written: usize,
    owns: PhantomData<T>,
}

impl List {
    const fn flag(self) -> u8 {
        1 << self as u8
    }
}

impl<T: Heap> Counted<T> {
    const HAS_PARTS: bool = size_of::<T::Part>() != 0;
    const COUNTS_PARTS: bool = Self::HAS_PARTS && !T::ONE_PART;
    const BYTES_COUNT: usize = 8 + 4 * Self::COUNTS_PARTS as usize;
    pub(crate) const BODY: usize = (Self::BYTES_COUNT + 4 * T::BYTES as usize).next_multiple_of(align_of::<T>());
    const PARTS: usize = (Self::BODY + size_of::<T>()).next_multiple_of(align_of::<T::Part>());

    fn shape(parts: usize, bytes: usize) -> Layout {
        const { assert!(align_of::<T>() <= 8 && align_of::<T::Part>() <= 8, "a body and its parts align to 8 at most") };
        let size = parts.checked_mul(size_of::<T::Part>()).and_then(|size| size.checked_add(Self::PARTS + bytes));
        let align = align_of::<Header>().max(align_of::<T>()).max(align_of::<T::Part>());
        Layout::from_size_align(size.expect("an object fits in memory"), align)
            .expect("an object fits in memory")
            .pad_to_align()
    }

    fn allocate(body: T, parts: usize, bytes: usize) -> NonNull<Header> {
        assert!(!T::ONE_PART || parts <= 1, "an object of one part is given one at most");
        let object = pools::take(Self::shape(parts, bytes)).cast::<Header>();
        let count = |count: usize| u32::try_from(count).expect("an object holds fewer than 2^32 parts");
        unsafe {
            let flags = if T::ONE_PART && parts == 1 { PART } else { 0 };
            object.write(Header { kind: T::KIND, flags: Cell::new(flags), count: Cell::new(1) });
            if Self::COUNTS_PARTS {
                object.byte_add(8).cast::<u32>().write(count(parts));
            }
            if T::BYTES {
                object.byte_add(Self::BYTES_COUNT).cast::<u32>().write(count(bytes));
            }
            object.byte_add(Self::BODY).cast::<T>().write(body);
        }
        object
    }

    pub(crate) fn new(body: T) -> Self {
        const { assert!(!Self::HAS_PARTS && !T::BYTES, "an object with parts is made with them") };
        Self { object: Self::allocate(body, 0, 0), owns: PhantomData }
    }

    pub(crate) fn made(
        body: T,
        parts: impl IntoIterator<IntoIter: ExactSizeIterator<Item = T::Part>>,
        bytes: &[u8],
    ) -> Self {
        assert!(T::BYTES || bytes.is_empty(), "only an object with bytes is given them");
        assert!(!T::TEXT || str::from_utf8(bytes).is_ok(), "an object's text is UTF-8");
        let mut parts = parts.into_iter();
        let count = parts.len();
        let object = Self::allocate(body, count, bytes.len());
        let mut filling = Filling::<T> { object, parts: count, bytes: bytes.len(), written: 0, owns: PhantomData };
        let at = unsafe { object.byte_add(Self::PARTS).cast::<T::Part>() };
        unsafe { at.add(count).cast::<u8>().copy_from_nonoverlapping(NonNull::from(bytes).cast(), bytes.len()) };
        while filling.written < count {
            let part = parts.next().expect("an object is given as many parts as it was told");
            unsafe { at.add(filling.written).write(part) };
            filling.written += 1;
        }
        mem::forget(filling);
        let made = Self { object, owns: PhantomData };
        assert!(parts.next().is_none(), "an object is given as many parts as it was told");
        made
    }

    unsafe fn shared(object: NonNull<Header>) -> Self {
        Self::clone(&ManuallyDrop::new(Self { object, owns: PhantomData }))
    }

    fn header(&self) -> &Header {
        let header = unsafe { self.object.as_ref() };
        debug_assert_eq!(header.kind, T::KIND, "an object is read as the kind it was made");
        debug_assert!(header.count.get() > 0, "an object is read only while it is held");
        header
    }

    fn body(&self) -> NonNull<T> {
        unsafe { self.object.byte_add(Self::BODY).cast() }
    }

    fn counts(&self) -> (usize, usize) {
        let read = |at: usize| unsafe { self.object.byte_add(at).cast::<u32>().read() } as usize;
        let flags = unsafe { self.object.as_ref() }.flags.get();
        let parts = if Self::COUNTS_PARTS { read(8) } else { usize::from(T::ONE_PART && flags & PART != 0) };
        (parts, if T::BYTES { read(Self::BYTES_COUNT) } else { 0 })
    }

    fn regions(&self) -> (NonNull<T::Part>, usize, NonNull<u8>, usize) {
        let (parts, bytes) = self.counts();
        let at = unsafe { self.object.byte_add(Self::PARTS).cast::<T::Part>() };
        (at, parts, unsafe { at.add(parts).cast() }, bytes)
    }

    pub(crate) fn count(this: &Self) -> u32 {
        this.header().count.get()
    }

    fn unique(this: &Self) -> bool {
        let header = this.header();
        header.count.get() == 1 && header.flags.get() & (LISTS | SITED) == 0
    }

    pub(crate) fn flags(this: &Self) -> u8 {
        this.header().flags.get() >> KIND_FLAGS
    }

    pub(crate) fn set_flags(this: &mut Self, flags: u8) {
        debug_assert!(flags.leading_zeros() >= KIND_FLAGS, "a kind's flags fit in the bits its header leaves them");
        let header = &this.header().flags;
        header.set(header.get() & !(u8::MAX << KIND_FLAGS) | flags << KIND_FLAGS);
    }

    pub(crate) fn ptr_eq(this: &Self, other: &Self) -> bool {
        this.object == other.object
    }

    pub(crate) fn as_ptr(this: &Self) -> *const T {
        this.body().as_ptr()
    }

    pub(crate) fn parts(this: &Self) -> &[T::Part] {
        this.header();
        let (at, parts, ..) = this.regions();
        unsafe { slice::from_raw_parts(at.as_ptr(), parts) }
    }

    pub(crate) fn bytes(this: &Self) -> &[u8] {
        this.header();
        let (.., at, bytes) = this.regions();
        unsafe { slice::from_raw_parts(at.as_ptr(), bytes) }
    }

    pub(crate) fn spelling(this: &Self) -> &str {
        const { assert!(T::TEXT, "only an object of text reads as text") };
        unsafe { str::from_utf8_unchecked(Self::bytes(this)) }
    }

    pub(crate) fn get_mut(this: &mut Self) -> Option<&mut T> {
        Self::unique(this).then(|| unsafe { this.body().as_mut() })
    }

    pub(crate) fn parts_mut(this: &mut Self) -> Option<&mut [T::Part]> {
        let (at, parts, ..) = this.regions();
        Self::unique(this).then(|| unsafe { slice::from_raw_parts_mut(at.as_ptr(), parts) })
    }

    pub(crate) fn bytes_mut(this: &mut Self) -> Option<&mut [u8]> {
        const { assert!(!T::TEXT, "an object's text is never written in place") };
        let (.., at, bytes) = this.regions();
        Self::unique(this).then(|| unsafe { slice::from_raw_parts_mut(at.as_ptr(), bytes) })
    }

    pub(crate) fn copy(this: &Self) -> Self
    where
        T: Clone,
        T::Part: Clone,
    {
        Self::made(T::clone(this), Self::parts(this).iter().cloned(), Self::bytes(this))
    }

    pub(crate) fn unshare(this: &mut Self)
    where
        T: Clone,
        T::Part: Clone,
    {
        if !Self::unique(this) {
            *this = Self::copy(this);
        }
    }

    pub(crate) fn make_mut(this: &mut Self) -> &mut T
    where
        T: Clone,
        T::Part: Clone,
    {
        Self::unshare(this);
        unsafe { this.body().as_mut() }
    }

    pub(crate) fn into_inner(this: Self) -> Option<T> {
        const { assert!(!mem::needs_drop::<T::Part>(), "an object whose parts need dropping gives them up in place") };
        if Self::count(&this) != 1 {
            return None;
        }
        let this = ManuallyDrop::new(this);
        let header = this.header();
        header.count.set(0);
        leave(header, this.object);
        let (parts, bytes) = this.counts();
        let body = unsafe { this.body().read() };
        unsafe { pools::give(this.object.cast(), Self::shape(parts, bytes)) };
        Some(body)
    }

    pub(crate) fn into_parts(this: Self) -> Option<(T, Vec<T::Part>)> {
        if Self::count(&this) != 1 {
            return None;
        }
        let this = ManuallyDrop::new(this);
        let header = this.header();
        header.count.set(0);
        leave(header, this.object);
        let (at, parts, _, bytes) = this.regions();
        let body = unsafe { this.body().read() };
        let mut taken = Vec::with_capacity(parts);
        unsafe {
            at.as_ptr().copy_to_nonoverlapping(taken.as_mut_ptr(), parts);
            taken.set_len(parts);
            pools::give(this.object.cast(), Self::shape(parts, bytes));
        }
        Some((body, taken))
    }

    pub(crate) fn list(this: &Self, list: List)
    where
        T: 'static,
    {
        let flags = &this.header().flags;
        if flags.get() & list.flag() == 0 {
            flags.set(flags.get() | list.flag());
            LISTED.with_borrow_mut(|listed| listed[list as usize].insert(this.object, TypeId::of::<T>()));
        }
    }

    pub(crate) fn is_listed(this: &Self, list: List) -> bool {
        this.header().flags.get() & list.flag() != 0
    }

    #[inline(never)]
    fn free(&self) {
        let header = self.header();
        header.count.set(0);
        leave(header, self.object);
        let (at, parts, _, bytes) = self.regions();
        unsafe {
            let parts = NonNull::slice_from_raw_parts(at, parts);
            self.body().as_mut().freeing(&mut *parts.as_ptr());
            self.body().drop_in_place();
            parts.drop_in_place();
        }
        unsafe { pools::give(self.object.cast(), Self::shape(parts, bytes)) };
    }
}

impl<T: Heap> Drop for Filling<T> {
    fn drop(&mut self) {
        let at = unsafe { self.object.byte_add(Counted::<T>::PARTS).cast::<T::Part>() };
        unsafe {
            NonNull::slice_from_raw_parts(at, self.written).drop_in_place();
            self.object.byte_add(Counted::<T>::BODY).cast::<T>().drop_in_place();
            pools::give(self.object.cast(), Counted::<T>::shape(self.parts, self.bytes));
        }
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
        unsafe { self.body().as_ref() }
    }
}

fn drawn() -> u64 {
    let drawn = DRAWN.try_update(Ordering::Relaxed, Ordering::Relaxed, |drawn| drawn.checked_add(1));
    drawn.expect("fewer than 2^64 counts are drawn") + 1
}

fn leave(header: &Header, object: NonNull<Header>) {
    let flags = header.flags.get();
    if flags & SITED != 0 {
        let _drawn = FREED.try_with(|freed| freed.set(drawn()));
    }
    if flags & LISTS != 0 {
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

pub(crate) fn listed<T: Heap + 'static>(list: List) -> Vec<Counted<T>> {
    let listed = LISTED.try_with(|listed| {
        let listed = listed.borrow();
        let of_type = listed[list as usize].iter().filter(|&(_, &listed)| listed == TypeId::of::<T>());
        of_type.map(|(&header, _)| unsafe { Counted::shared(header) }).collect()
    });
    listed.unwrap_or_default()
}

impl Site {
    pub(crate) fn chosen(
        &self,
        version: [u64; 2],
        sits: impl FnOnce(&[u64; SITE_KINDS]) -> bool,
    ) -> Option<Counted<Function>> {
        if self.version != version || !sits(&self.kinds) || FREED.try_with(Cell::get) != Ok(self.freed) {
            return None;
        }
        self.function.map(|function| unsafe { Counted::shared(function) })
    }

    pub(crate) fn of(version: [u64; 2], kinds: [u64; SITE_KINDS], function: &Counted<Function>) -> Self {
        let flags = &function.header().flags;
        flags.set(flags.get() | SITED);
        Self { version, freed: FREED.try_with(Cell::get).unwrap_or(0), kinds, function: Some(function.object) }
    }
}

impl<T> Array<T> {
    pub(crate) const fn new() -> Self {
        Self { length: 0, capacity: 0, pointer: NonNull::dangling(), owns: PhantomData }
    }

    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self::from(Vec::with_capacity(capacity))
    }

    #[cfg(any(test, not(feature = "runner")))]
    pub(crate) fn capacity(&self) -> usize {
        self.capacity
    }

    pub(crate) fn into_vec(self) -> Vec<T> {
        let this = ManuallyDrop::new(self);
        unsafe { Vec::from_raw_parts(this.pointer.as_ptr(), this.length, this.capacity) }
    }

    pub(crate) fn edit(&mut self) -> Editing<'_, T> {
        let held = mem::take(self).into_vec();
        Editing { array: self, held }
    }

    #[inline]
    pub(crate) fn push(&mut self, item: T) {
        if self.length == self.capacity {
            return self.edit().push(item);
        }
        unsafe { self.pointer.add(self.length).write(item) };
        self.length += 1;
    }
}

impl<T> From<Vec<T>> for Array<T> {
    fn from(held: Vec<T>) -> Self {
        let mut held = ManuallyDrop::new(held);
        let pointer = NonNull::new(held.as_mut_ptr()).expect("a vec's pointer is never null");
        Self { length: held.len(), capacity: held.capacity(), pointer, owns: PhantomData }
    }
}

impl<T> Default for Array<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Drop for Array<T> {
    fn drop(&mut self) {
        drop(unsafe { Vec::from_raw_parts(self.pointer.as_ptr(), self.length, self.capacity) });
    }
}

impl<T> Deref for Array<T> {
    type Target = [T];

    #[inline]
    fn deref(&self) -> &[T] {
        unsafe { slice::from_raw_parts(self.pointer.as_ptr(), self.length) }
    }
}

impl<T> DerefMut for Array<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [T] {
        unsafe { slice::from_raw_parts_mut(self.pointer.as_ptr(), self.length) }
    }
}

impl<T: Clone> Clone for Array<T> {
    fn clone(&self) -> Self {
        Self::from(self.to_vec())
    }
}

impl<T> FromIterator<T> for Array<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        Self::from(Vec::from_iter(items))
    }
}

impl<T> Extend<T> for Array<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, items: I) {
        self.edit().extend(items);
    }
}

impl<T> IntoIterator for Array<T> {
    type Item = T;
    type IntoIter = vec::IntoIter<T>;

    fn into_iter(self) -> vec::IntoIter<T> {
        self.into_vec().into_iter()
    }
}

impl<'a, T> IntoIterator for &'a Array<T> {
    type Item = &'a T;
    type IntoIter = slice::Iter<'a, T>;

    fn into_iter(self) -> slice::Iter<'a, T> {
        self.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut Array<T> {
    type Item = &'a mut T;
    type IntoIter = slice::IterMut<'a, T>;

    fn into_iter(self) -> slice::IterMut<'a, T> {
        self.iter_mut()
    }
}

unsafe impl<T: Send> Send for Array<T> {}

unsafe impl<T: Sync> Sync for Array<T> {}

impl<T> Deref for Editing<'_, T> {
    type Target = Vec<T>;

    fn deref(&self) -> &Vec<T> {
        &self.held
    }
}

impl<T> DerefMut for Editing<'_, T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        &mut self.held
    }
}

impl<T> Drop for Editing<'_, T> {
    fn drop(&mut self) {
        *self.array = Array::from(mem::take(&mut self.held));
    }
}

impl Words {
    pub(crate) fn as_str(&self) -> &str {
        unsafe { str::from_utf8_unchecked(&self.0) }
    }

    pub(crate) fn edit(&mut self) -> Writing<'_> {
        let held = unsafe { String::from_utf8_unchecked(mem::take(self).0.into_vec()) };
        Writing { words: self, held }
    }
}

impl From<String> for Words {
    fn from(held: String) -> Self {
        Self(Array::from(held.into_bytes()))
    }
}

impl From<&str> for Words {
    fn from(held: &str) -> Self {
        Self::from(held.to_owned())
    }
}

impl Deref for Words {
    type Target = str;

    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl Display for Words {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(self.as_str(), formatter)
    }
}

impl Deref for Writing<'_> {
    type Target = String;

    fn deref(&self) -> &String {
        &self.held
    }
}

impl DerefMut for Writing<'_> {
    fn deref_mut(&mut self) -> &mut String {
        &mut self.held
    }
}

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        *self.words = Words::from(mem::take(&mut self.held));
    }
}

impl From<PathBuf> for Filename {
    fn from(path: PathBuf) -> Self {
        Self(Array::from(path.into_os_string().into_encoded_bytes()))
    }
}

impl Deref for Filename {
    type Target = Path;

    fn deref(&self) -> &Path {
        Path::new(unsafe { OsStr::from_encoded_bytes_unchecked(&self.0) })
    }
}

impl Short {
    pub(crate) fn new(text: &str) -> Option<Self> {
        let mut bytes = [0; SHORT];
        bytes.get_mut(..text.len())?.copy_from_slice(text.as_bytes());
        Some(Self { length: u8::try_from(text.len()).ok()?, bytes })
    }

    #[inline]
    pub(crate) fn as_str(&self) -> &str {
        unsafe { str::from_utf8_unchecked(&self.bytes[..usize::from(self.length)]) }
    }
}

impl<T> Maybe<T> {
    pub(crate) fn get(&self) -> Option<&T> {
        match self {
            Self::Nothing => None,
            Self::Just(held) => Some(held),
        }
    }

    pub(crate) fn get_mut(&mut self) -> Option<&mut T> {
        match self {
            Self::Nothing => None,
            Self::Just(held) => Some(held),
        }
    }

    pub(crate) fn take(&mut self) -> Option<T> {
        mem::take(self).into()
    }
}

impl<T> From<Option<T>> for Maybe<T> {
    fn from(held: Option<T>) -> Self {
        held.map_or(Self::Nothing, Self::Just)
    }
}

impl<T> From<Maybe<T>> for Option<T> {
    fn from(held: Maybe<T>) -> Self {
        match held {
            Maybe::Nothing => None,
            Maybe::Just(held) => Some(held),
        }
    }
}

impl<T> Lent<T> {
    pub(crate) fn new(value: T) -> Self {
        Self::beside((), value)
    }
}

impl<T, B> Lent<T, B> {
    pub(crate) fn beside(beside: B, value: T) -> Self {
        Self { beside, mark: Cell::new(0), value: UnsafeCell::new(value) }
    }

    pub(crate) fn try_borrow(&self) -> Option<Ref<'_, T>> {
        let lent = self.mark.get();
        (lent < WRITING - 1).then(|| {
            self.mark.set(lent + 1);
            Ref { value: NonNull::from(unsafe { &*self.value.get() }), mark: Some(&self.mark) }
        })
    }

    #[track_caller]
    pub(crate) fn borrow(&self) -> Ref<'_, T> {
        self.try_borrow().expect("a value is read while nothing writes it")
    }

    pub(crate) fn try_borrow_mut(&self) -> Option<RefMut<'_, T>> {
        (self.mark.get() == 0).then(|| {
            self.mark.set(WRITING);
            RefMut { value: NonNull::from(unsafe { &mut *self.value.get() }), mark: &self.mark, lent: PhantomData }
        })
    }

    #[track_caller]
    pub(crate) fn borrow_mut(&self) -> RefMut<'_, T> {
        self.try_borrow_mut().expect("a value is written while nothing reads it")
    }

    pub(crate) fn is_lent(&self) -> bool {
        self.mark.get() != 0
    }

    pub(crate) fn get_mut(&mut self) -> &mut T {
        self.value.get_mut()
    }

    #[track_caller]
    pub(crate) fn replace(&self, value: T) -> T {
        mem::replace(&mut *self.borrow_mut(), value)
    }
}

impl<'a, T: ?Sized> Ref<'a, T> {
    pub(crate) fn unmarked(value: &'a T) -> Self {
        Self { value: NonNull::from(value), mark: None }
    }

    pub(crate) fn map<U: ?Sized>(this: Self, read: impl FnOnce(&T) -> &U) -> Ref<'a, U> {
        let this = ManuallyDrop::new(this);
        Ref { value: NonNull::from(read(unsafe { this.value.as_ref() })), mark: this.mark }
    }
}

impl<T: ?Sized> Deref for Ref<'_, T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        unsafe { self.value.as_ref() }
    }
}

impl<T: ?Sized> Drop for Ref<'_, T> {
    #[inline]
    fn drop(&mut self) {
        if let Some(mark) = self.mark {
            mark.set(mark.get() - 1);
        }
    }
}

impl<T: ?Sized + Display> Display for Ref<'_, T> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(&**self, formatter)
    }
}

impl<T: ?Sized + Debug> Debug for Ref<'_, T> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        Debug::fmt(&**self, formatter)
    }
}

impl<'a, T: ?Sized> RefMut<'a, T> {
    pub(crate) fn filter_map<U: ?Sized>(
        this: Self,
        write: impl FnOnce(&mut T) -> Option<&mut U>,
    ) -> Result<RefMut<'a, U>, Self> {
        let mut this = ManuallyDrop::new(this);
        match write(unsafe { this.value.as_mut() }) {
            Some(value) => Ok(RefMut { value: NonNull::from(value), mark: this.mark, lent: PhantomData }),
            None => Err(ManuallyDrop::into_inner(this)),
        }
    }
}

impl<T: ?Sized> Deref for RefMut<'_, T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        unsafe { self.value.as_ref() }
    }
}

impl<T: ?Sized> DerefMut for RefMut<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        unsafe { self.value.as_mut() }
    }
}

impl<T: ?Sized> Drop for RefMut<'_, T> {
    #[inline]
    fn drop(&mut self) {
        self.mark.set(0);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::sync::Mutex;
    use std::{ptr, thread};

    use num_bigint::BigInt;

    use super::{Counted, Heap, Kind, List, STUCK, Site, listed};
    use crate::error::Position;
    use crate::net::Handle;
    use crate::numbers::{self, Big};
    use crate::optimizing::{KINDS, PLAIN, STAMPED};
    use crate::readers::Reader;
    use crate::stepping;
    use crate::tests::interpreter;
    use crate::value::{Cons, Function, Symbol, Value};

    #[derive(Clone)]
    pub(super) struct Packed;

    struct Late(RefCell<Option<(Site, Counted<Function>)>>);

    static CHOSEN: Mutex<Vec<bool>> = Mutex::new(Vec::new());

    thread_local! {
        static LATE: Late = const { Late(RefCell::new(None)) };
    }

    impl Drop for Late {
        fn drop(&mut self) {
            let Some((site, function)) = self.0.take() else { return };
            drop(function);
            if let Ok(mut chosen) = CHOSEN.lock() {
                chosen.push(site.chosen([1, 2], |_| true).is_some());
            }
        }
    }

    impl Heap for Packed {
        const KIND: Kind = Kind::Record;
        const BYTES: bool = true;
        type Part = Value;
    }

    fn cell(value: Value) -> Counted<Cell<Value>> {
        Counted::new(Cell::new(value))
    }

    fn word<T: Heap>(object: &Counted<T>, at: usize) -> usize {
        unsafe { object.object.cast::<u8>().add(at).cast::<usize>().read() }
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
        let held = || listed::<Cell<Value>>(List::Candidates).len();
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
    fn a_list_hands_back_only_the_objects_of_the_type_asked_for_whatever_kind_another_names() {
        struct Other;
        impl Heap for Other {
            const KIND: Kind = Kind::Cell;
            type Part = ();
        }
        let held = || listed::<Cell<Value>>(List::Candidates).len();
        let (before, other) = (held(), Counted::new(Other));
        Counted::list(&other, List::Candidates);
        assert_eq!(held(), before);
        assert_eq!(listed::<Other>(List::Candidates).len(), 1);
    }

    #[test]
    fn an_object_in_a_list_lends_itself_to_no_writer_so_a_write_copies_it() {
        let mut packed = Counted::made(Packed, [Value::Integer(1)], &[2]);
        Counted::list(&packed, List::Noted);
        assert!(Counted::get_mut(&mut packed).is_none() && Counted::parts_mut(&mut packed).is_none());
        assert!(Counted::bytes_mut(&mut packed).is_none());
        let listed = Counted::as_ptr(&packed);
        Counted::make_mut(&mut packed);
        assert_ne!(Counted::as_ptr(&packed), listed);
        assert!(Counted::bytes_mut(&mut packed).is_some_and(|bytes| *bytes == [2]));
    }

    #[test]
    fn a_site_hands_back_nothing_once_its_function_is_freed_and_lends_the_function_to_no_writer() {
        let mut function = Counted::new(Function::object(Symbol::fresh("f"), 0));
        let site = Site::of([1, 2], [3; 4], &function);
        assert!(Counted::get_mut(&mut function).is_none());
        drop(function);
        assert!(site.chosen([1, 2], |_| true).is_none());
        let mut held = Some(Counted::new(Function::object(Symbol::fresh("g"), 0)));
        let site = Site::of([1, 2], [3; 4], held.as_ref().expect("a function"));
        assert!(site.chosen([1, 2], |_| held.take().is_some()).is_none());
    }

    #[test]
    fn a_site_hands_back_nothing_once_its_function_is_freed_as_its_thread_ends_whichever_thread_local_ends_first() {
        thread::spawn(|| {
            let first = Counted::new(Function::object(Symbol::fresh("f"), 0));
            Site::of([1, 2], [3; 4], &first);
            drop(first);
            let function = Counted::new(Function::object(Symbol::fresh("g"), 0));
            let site = Site::of([1, 2], [3; 4], &function);
            LATE.with(|late| late.0.replace(Some((site, function))));
        })
        .join()
        .expect("the thread ends");
        assert_eq!(*CHOSEN.lock().expect("the site was asked"), [false]);
    }

    #[test]
    fn a_site_holds_its_function_uncounted_and_hands_it_back_only_at_the_version_it_noted() {
        let function = Counted::new(Function::object(Symbol::fresh("f"), 0));
        let site = Site::of([1, 2], [3; 4], &function);
        assert_eq!(Counted::count(&function), 1);
        assert!(site.chosen([1, 3], |_| true).is_none());
        assert!(site.chosen([1, 2], |kinds| *kinds != [3; 4]).is_none());
        let chosen = site.chosen([1, 2], |kinds| *kinds == [3; 4]).expect("the noted function");
        assert!(Counted::ptr_eq(&chosen, &function));
        assert_eq!(Counted::count(&function), 2);
    }

    #[test]
    fn a_site_still_hands_back_its_function_after_another_thread_frees_one_a_site_held() {
        let function = Counted::new(Function::object(Symbol::fresh("f"), 0));
        let site = Site::of([1, 2], [3; 4], &function);
        thread::spawn(|| {
            let other = Counted::new(Function::object(Symbol::fresh("g"), 0));
            Site::of([1, 2], [3; 4], &other);
        })
        .join()
        .expect("the thread ends");
        assert!(site.chosen([1, 2], |_| true).is_some());
    }

    #[test]
    fn a_cell_is_its_header_and_two_values_in_40_bytes_and_a_read_cell_holds_its_position_after_them_in_56() {
        let at = Position { source: 3, line: 4, column: 5 };
        let cells = [None, Some(at)].map(|position| match Value::cons(Value::Integer(1), Value::Empty, position) {
            Value::Cons(cell) => cell,
            _ => unreachable!("a cons is a cell"),
        });
        for cell in &cells {
            let header = cell.object.as_ptr().addr();
            let (first, rest) = (ptr::from_ref(&cell.first).addr(), ptr::from_ref(&cell.rest).addr());
            assert_eq!((first - header, rest - header), (8, 24));
        }
        let sizes = cells.each_ref().map(|cell| {
            let (parts, bytes) = cell.counts();
            Counted::<Cons>::shape(parts, bytes).size()
        });
        let position = unsafe { cells[1].object.cast::<u8>().add(40).cast::<[u32; 3]>().read() };
        assert_eq!((sizes, position), ([40, 56], [3, 4, 5]));
        assert_eq!((cells[0].position(), cells[1].position()), (None, Some(at)));
    }

    #[test]
    fn a_read_cell_written_in_place_drops_its_position_and_shorthand_mark_and_keeps_its_size() {
        let at = Position { source: 3, line: 4, column: 5 };
        let Value::Cons(mut cell) = Value::placed(Value::Integer(1), Value::Empty, Some(at), true) else {
            panic!("a cell")
        };
        let shared = Counted::clone(&cell);
        assert!(cell.unplaced_mut().is_none());
        assert!(shared.is_shorthand() && shared.position() == Some(at));
        drop(shared);
        assert!(cell.unplaced_mut().is_some());
        assert!(!cell.is_shorthand() && cell.position().is_none());
        assert_eq!(cell.counts(), (1, 0));
    }

    #[test]
    fn a_big_integer_is_its_header_a_count_of_limbs_a_sign_byte_and_its_limbs_inline_from_byte_16() {
        for (sign, negative) in [(1, 0), (-1, 1)] {
            let Value::Big(integer) = numbers::value(BigInt::from(sign * (3_i128 << 64 | 5))) else { panic!("a big") };
            let header = integer.object.cast::<u8>();
            let (count, byte) = unsafe { (header.add(8).cast::<u32>().read(), header.add(12).read()) };
            let (parts, bytes) = integer.counts();
            let size = Counted::<Big>::shape(parts, bytes).size();
            assert_eq!((count, byte, [word(&integer, 16), word(&integer, 24)], size), (2, negative, [5, 3], 32));
        }
    }

    #[test]
    fn a_string_is_its_header_version_fields_length_capacity_and_a_pointer_to_bytes_of_their_own() {
        let text = "a".repeat(80);
        let Value::String(_, string) = Value::string(text.clone()) else { panic!("a string") };
        let [records, versions, length, capacity, bytes, index] = [8, 16, 24, 32, 40, 48].map(|at| word(&string, at));
        assert_eq!((records, versions, length, index), (0, 0, 80, 0));
        assert!(capacity >= 80);
        assert_eq!(unsafe { std::slice::from_raw_parts(bytes as *const u8, length) }, text.as_bytes());
    }

    #[test]
    fn a_string_of_at_most_14_bytes_lies_in_its_value_its_length_in_byte_1_and_its_bytes_from_byte_2() {
        let held = Value::string("fourteen bytes");
        let bytes = unsafe { (&raw const held).cast::<[u8; 16]>().read() };
        assert_eq!((bytes[1], &bytes[2..]), (14, &b"fourteen bytes"[..]));
        assert!(matches!(Value::string("é".repeat(7)), Value::Short(short) if short.as_str() == "é".repeat(7)));
        assert!(matches!(Value::string(""), Value::Short(short) if short.as_str().is_empty()));
        assert!(matches!(Value::string("fifteen bytes!!"), Value::String(..)));
    }

    #[test]
    fn a_strings_index_is_one_object_of_its_count_and_the_place_of_every_64th_character_made_at_its_first_read() {
        let Value::String(stamp, string) = Value::string("\u{e9}".repeat(130)) else { panic!("a string") };
        assert_eq!(word(&string, 48), 0);
        assert_eq!(string.places(stamp).start(129), Some(258));
        let index = std::ptr::with_exposed_provenance::<u8>(word(&string, 48));
        let [count, marked, first, second] = [16, 24, 32, 40].map(|at| unsafe { index.add(at).cast::<usize>().read() });
        assert_eq!((unsafe { index.read() }, count, marked, first, second), (Kind::Index as u8, 130, 2, 128, 256));
    }

    #[test]
    fn the_kinds_handed_to_the_compiler_name_each_values_kind_byte_and_whether_it_is_plain_or_stamped() {
        let text = "(record point x) \
                    (list () false true 1 1.5 (float32 1.5) (* 4294967296 4294967296) 'a :a '(1) {:a 1} #{1} [1] \
                    (point :x 1) \"more than fourteen\" \"short\" (fn (x) x))";
        let loaded = interpreter().load(text).unwrap().into_value();
        let Value::Cons(cell) = Value::list(&[Value::Integer(1)]) else { panic!("a list") };
        let Value::Handle(handle) = Handle::reader("lines", Reader::Lines(Box::default())) else { panic!("a handle") };
        let built = [Value::Gone, Value::Handle(handle), Value::Comma(Counted::clone(&cell)), Value::CommaAt(cell)];
        let samples: Vec<Value> = stepping::items(&loaded).owned().unwrap().into_iter().chain(built).collect();
        let names = [
            "empty", "false", "true", "integer", "float", "float32", "big", "symbol", "keyword", "cons", "table",
            "set", "vector", "record", "string", "short", "function", "gone", "handle", "comma", "comma-at",
        ];
        assert_eq!(samples.len(), names.len());
        for (sample, name) in samples.into_iter().zip(names) {
            let kind = unsafe { (&raw const sample).cast::<u8>().read() };
            assert_eq!(KINDS[usize::from(kind)], name);
            assert_eq!(sample.is_plain(), PLAIN.contains(&name), "{name}");
            let stamped = matches!(sample, Value::Table(..) | Value::Set(..) | Value::Vector(..) | Value::String(..));
            assert_eq!(stamped, STAMPED.contains(&name), "{name}");
        }
    }

    #[test]
    fn a_handle_holds_its_name_inline_after_its_fields() {
        let Value::Handle(handle) = Handle::reader("lines", Reader::Lines(Box::default())) else { panic!("a handle") };
        let after = Counted::as_ptr(&handle).addr() + size_of::<Handle>();
        assert_eq!((Counted::spelling(&handle), Counted::bytes(&handle).as_ptr().addr()), ("lines", after));
    }

    #[test]
    fn a_record_holds_its_counts_its_type_and_then_its_values_and_packed_bytes_inline() {
        let text = "(record point x (y :int32)) (point :x 'named :y 7)";
        let Value::Record(record) = interpreter().load(text).unwrap().into_value() else { panic!("a record") };
        let counts = unsafe { record.object.cast::<u8>().add(8).cast::<[u32; 2]>().read() };
        assert_eq!(counts, [1, 4]);
        assert_eq!(word(&record, 16), record.made_as.object.as_ptr().addr());
        assert!(matches!(&record.values()[0], Value::Symbol(name) if name.name() == "named"));
        assert_eq!(record.values().as_ptr().addr(), record.object.as_ptr().addr() + 24);
        assert_eq!(record.packed().as_ptr().addr(), record.object.as_ptr().addr() + 40);
        assert_eq!(record.packed(), 7_i32.to_le_bytes());
    }
}
