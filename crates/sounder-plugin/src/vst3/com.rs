//! The COM objects that Sounder gives to VST3 plugins.
//!
//! - [`HostApplication`] is the host context of each plugin. It makes
//!   [`Message`] objects for the messages between component and controller.
//! - [`ComponentHandler`] gets the parameter edits of the plugin controller.
//! - [`MemoryStream`] carries plugin states.
//! - [`ParamChanges`] and [`EventList`] carry the parameter changes and the
//!   note events of one block. They are made before the audio thread uses
//!   them and do not allocate in the process path.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use vst3::Steinberg::Linux::IRunLoop;
use vst3::Steinberg::Vst::{
    Event, IAttributeList, IAttributeListTrait, IComponentHandler, IComponentHandlerTrait,
    IEventList, IEventListTrait, IHostApplication, IHostApplicationTrait, IMessage, IMessageTrait,
    IParamValueQueue, IParamValueQueueTrait, IParameterChanges, IParameterChangesTrait, ParamID,
    ParamValue, String128, TChar,
};
use vst3::Steinberg::{
    FIDString, IBStream, IBStreamTrait, TUID, int32, int64, kInvalidArgument, kResultFalse,
    kResultOk, tresult, uint32,
};
use vst3::{Class, ComWrapper, Interface};

use super::link::{ControllerEdit, EditStep};
use super::run_loop::{HostRunLoop, forward_run_loop};

/// The largest number of points of one parameter in one block.
const QUEUE_POINTS: usize = 16;

/// Copy `text` into a zero-ended UTF-16 buffer and cut it to the buffer size.
pub(crate) fn copy_wstring(text: &str, buffer: &mut [TChar]) {
    let mut length = 0;
    for (unit, slot) in text.encode_utf16().zip(buffer.iter_mut()) {
        *slot = unit as TChar;
        length += 1;
    }
    if let Some(end) = buffer.get_mut(length.min(buffer.len().saturating_sub(1))) {
        *end = 0;
    }
}

/// Give the text of a zero-ended UTF-16 buffer.
pub(crate) fn wstring(buffer: &[TChar]) -> String {
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// Give the text of a zero-ended byte buffer.
pub(crate) fn cstring(buffer: &[c_char]) -> String {
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    let bytes: Vec<u8> = buffer[..end].iter().map(|c| *c as u8).collect();
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

/// The host context of a plugin. Some plugins ask it for the run loop.
pub(crate) struct HostApplication {
    pub(crate) run_loop: HostRunLoop,
}

impl Class for HostApplication {
    type Interfaces = (IHostApplication, IRunLoop);
}

forward_run_loop!(HostApplication);

impl IHostApplicationTrait for HostApplication {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        // SAFETY: the plugin gives a buffer of 128 characters (VST3 API).
        let Some(name) = (unsafe { name.as_mut() }) else {
            return kInvalidArgument;
        };
        copy_wstring("Sounder", name);
        kResultOk
    }

    unsafe fn createInstance(
        &self,
        cid: *mut TUID,
        iid: *mut TUID,
        obj: *mut *mut c_void,
    ) -> tresult {
        // SAFETY: the plugin gives two class IDs of 16 bytes and a place for
        // the object (VST3 API). Null pointers are checked first.
        unsafe {
            if cid.is_null() || iid.is_null() || obj.is_null() {
                return kInvalidArgument;
            }
            let message = *IMessage::IID.as_ptr().cast::<TUID>();
            if *cid != message || *iid != message {
                *obj = std::ptr::null_mut();
                return kResultFalse;
            }
            match ComWrapper::new(Message::default()).to_com_ptr::<IMessage>() {
                Some(ptr) => {
                    *obj = ptr.into_raw().cast();
                    kResultOk
                }
                None => kResultFalse,
            }
        }
    }
}

/// A message between the component and the controller of a plugin.
pub(crate) struct Message {
    id: RefCell<CString>,
    attributes: ComWrapper<AttributeList>,
}

impl Default for Message {
    fn default() -> Self {
        Self {
            id: RefCell::new(CString::default()),
            attributes: ComWrapper::new(AttributeList::default()),
        }
    }
}

impl Class for Message {
    type Interfaces = (IMessage,);
}

impl IMessageTrait for Message {
    unsafe fn getMessageID(&self) -> FIDString {
        self.id.borrow().as_ptr()
    }

    unsafe fn setMessageID(&self, id: FIDString) {
        if !id.is_null() {
            // SAFETY: the plugin gives a zero-ended text (VST3 API).
            *self.id.borrow_mut() = unsafe { CStr::from_ptr(id) }.to_owned();
        }
    }

    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        // A pointer without a new reference: the message keeps the list (VST3 API).
        self.attributes
            .as_com_ref::<IAttributeList>()
            .map_or(std::ptr::null_mut(), |list| list.as_ptr())
    }
}

/// One value in an attribute list.
enum Attribute {
    Int(i64),
    Float(f64),
    Text(Vec<TChar>),
    Binary(Vec<u8>),
}

/// The attributes of a message.
#[derive(Default)]
pub(crate) struct AttributeList {
    values: RefCell<HashMap<CString, Attribute>>,
}

impl Class for AttributeList {
    type Interfaces = (IAttributeList,);
}

impl AttributeList {
    /// Store `value` under the key `id`.
    ///
    /// # Safety
    ///
    /// `id` must be null or a zero-ended text.
    unsafe fn set(&self, id: *const c_char, value: Attribute) -> tresult {
        if id.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: the caller gives a zero-ended text.
        let key = unsafe { CStr::from_ptr(id) }.to_owned();
        self.values.borrow_mut().insert(key, value);
        kResultOk
    }

    /// Give the value under `id`, or `None`.
    ///
    /// # Safety
    ///
    /// `id` must be null or a zero-ended text.
    unsafe fn with<T>(
        &self,
        id: *const c_char,
        read: impl FnOnce(&Attribute) -> Option<T>,
    ) -> Option<T> {
        if id.is_null() {
            return None;
        }
        // SAFETY: the caller gives a zero-ended text.
        let key = unsafe { CStr::from_ptr(id) };
        self.values.borrow().get(key).and_then(read)
    }
}

impl IAttributeListTrait for AttributeList {
    unsafe fn setInt(&self, id: *const c_char, value: int64) -> tresult {
        // SAFETY: the plugin gives a zero-ended key (VST3 API).
        unsafe { self.set(id, Attribute::Int(value)) }
    }

    unsafe fn getInt(&self, id: *const c_char, value: *mut int64) -> tresult {
        // SAFETY: the plugin gives a zero-ended key and a place for the value.
        unsafe {
            match self.with(id, |a| match a {
                Attribute::Int(v) => Some(*v),
                _ => None,
            }) {
                Some(v) if !value.is_null() => {
                    *value = v;
                    kResultOk
                }
                _ => kResultFalse,
            }
        }
    }

    unsafe fn setFloat(&self, id: *const c_char, value: f64) -> tresult {
        // SAFETY: the plugin gives a zero-ended key (VST3 API).
        unsafe { self.set(id, Attribute::Float(value)) }
    }

    unsafe fn getFloat(&self, id: *const c_char, value: *mut f64) -> tresult {
        // SAFETY: the plugin gives a zero-ended key and a place for the value.
        unsafe {
            match self.with(id, |a| match a {
                Attribute::Float(v) => Some(*v),
                _ => None,
            }) {
                Some(v) if !value.is_null() => {
                    *value = v;
                    kResultOk
                }
                _ => kResultFalse,
            }
        }
    }

    unsafe fn setString(&self, id: *const c_char, string: *const TChar) -> tresult {
        if string.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: the plugin gives a zero-ended key and a zero-ended UTF-16 text.
        unsafe {
            let mut text = Vec::new();
            let mut at = string;
            while *at != 0 {
                text.push(*at);
                at = at.add(1);
            }
            self.set(id, Attribute::Text(text))
        }
    }

    unsafe fn getString(&self, id: *const c_char, string: *mut TChar, size: uint32) -> tresult {
        let units = size as usize / size_of::<TChar>();
        if string.is_null() || units == 0 {
            return kInvalidArgument;
        }
        // SAFETY: the plugin gives a zero-ended key and a buffer of `size` bytes.
        unsafe {
            let Some(text) = self.with(id, |a| match a {
                Attribute::Text(t) => Some(t.clone()),
                _ => None,
            }) else {
                return kResultFalse;
            };
            let buffer = std::slice::from_raw_parts_mut(string, units);
            let count = text.len().min(units - 1);
            buffer[..count].copy_from_slice(&text[..count]);
            buffer[count] = 0;
            kResultOk
        }
    }

    unsafe fn setBinary(&self, id: *const c_char, data: *const c_void, size: uint32) -> tresult {
        let bytes = if data.is_null() || size == 0 {
            Vec::new()
        } else {
            // SAFETY: the plugin gives `size` bytes at `data` (VST3 API).
            unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) }.to_vec()
        };
        // SAFETY: the plugin gives a zero-ended key (VST3 API).
        unsafe { self.set(id, Attribute::Binary(bytes)) }
    }

    unsafe fn getBinary(
        &self,
        id: *const c_char,
        data: *mut *const c_void,
        size: *mut uint32,
    ) -> tresult {
        if id.is_null() || data.is_null() || size.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: the key is a zero-ended text. The bytes stay in the list
        // until the next change of this key, as the VST3 API expects.
        unsafe {
            let key = CStr::from_ptr(id);
            match self.values.borrow().get(key) {
                Some(Attribute::Binary(bytes)) => {
                    *data = bytes.as_ptr().cast();
                    *size = bytes.len() as uint32;
                    kResultOk
                }
                _ => kResultFalse,
            }
        }
    }
}

/// The receiver of the parameter edits that a plugin controller makes, for
/// example in its window. The plugin can call it from any thread.
#[derive(Default)]
pub(crate) struct ComponentHandler {
    edits: Mutex<Vec<ControllerEdit>>,
    restart: AtomicI32,
    /// Tells that Sounder gives a value to the controller now.
    muted: AtomicBool,
}

impl ComponentHandler {
    /// Note one step of an edit.
    pub(crate) fn note(&self, id: ParamID, step: EditStep) {
        // A plugin that repeats the value of Sounder makes no edit.
        if !self.muted.load(Ordering::Acquire)
            && let Ok(mut edits) = self.edits.lock()
        {
            edits.push(ControllerEdit { id, step });
        }
    }

    /// Ignore the edits while `call` gives a value of Sounder to the controller.
    pub(crate) fn muted(&self, call: impl FnOnce()) {
        self.muted.store(true, Ordering::Release);
        call();
        self.muted.store(false, Ordering::Release);
    }

    /// Give the edits since the last call.
    pub(crate) fn take_edits(&self) -> Vec<ControllerEdit> {
        self.edits
            .lock()
            .map(|mut edits| std::mem::take(&mut *edits))
            .unwrap_or_default()
    }

    /// Give the restart flags in `mask` since the last call. The other flags stay.
    pub(crate) fn take_restart(&self, mask: i32) -> i32 {
        self.restart.fetch_and(!mask, Ordering::AcqRel) & mask
    }
}

impl Class for ComponentHandler {
    type Interfaces = (IComponentHandler,);
}

impl IComponentHandlerTrait for ComponentHandler {
    unsafe fn beginEdit(&self, id: ParamID) -> tresult {
        self.note(id, EditStep::Begin);
        kResultOk
    }

    unsafe fn performEdit(&self, id: ParamID, value: ParamValue) -> tresult {
        if !value.is_finite() {
            return kInvalidArgument;
        }
        self.note(id, EditStep::Value(value.clamp(0.0, 1.0)));
        kResultOk
    }

    unsafe fn endEdit(&self, id: ParamID) -> tresult {
        self.note(id, EditStep::End);
        kResultOk
    }

    unsafe fn restartComponent(&self, flags: int32) -> tresult {
        self.restart.fetch_or(flags, Ordering::AcqRel);
        kResultOk
    }
}

/// A stream of bytes in memory, for plugin states.
#[derive(Default)]
pub(crate) struct MemoryStream {
    data: RefCell<Vec<u8>>,
    position: Cell<usize>,
}

impl MemoryStream {
    /// Make a stream that reads `bytes` from the start.
    pub(crate) fn reading(bytes: &[u8]) -> Self {
        Self {
            data: RefCell::new(bytes.to_vec()),
            position: Cell::new(0),
        }
    }

    /// Give all bytes of the stream.
    pub(crate) fn bytes(&self) -> Vec<u8> {
        self.data.borrow().clone()
    }
}

impl Class for MemoryStream {
    type Interfaces = (IBStream,);
}

impl IBStreamTrait for MemoryStream {
    unsafe fn read(&self, buffer: *mut c_void, count: int32, done: *mut int32) -> tresult {
        let data = self.data.borrow();
        let start = self.position.get().min(data.len());
        let count = usize::try_from(count).unwrap_or(0).min(data.len() - start);
        if count > 0 {
            if buffer.is_null() {
                return kInvalidArgument;
            }
            // SAFETY: the plugin gives a buffer of at least `count` bytes.
            unsafe {
                std::ptr::copy_nonoverlapping(data[start..].as_ptr(), buffer.cast(), count);
            }
        }
        self.position.set(start + count);
        if !done.is_null() {
            // SAFETY: a non-null place for the count (VST3 API).
            unsafe { *done = count as int32 };
        }
        kResultOk
    }

    unsafe fn write(&self, buffer: *mut c_void, count: int32, done: *mut int32) -> tresult {
        let count = usize::try_from(count).unwrap_or(0);
        if count > 0 && buffer.is_null() {
            return kInvalidArgument;
        }
        let mut data = self.data.borrow_mut();
        let start = self.position.get();
        if data.len() < start + count {
            data.resize(start + count, 0);
        }
        if count > 0 {
            // SAFETY: the plugin gives `count` bytes at `buffer`.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    buffer.cast::<u8>(),
                    data[start..].as_mut_ptr(),
                    count,
                );
            }
        }
        self.position.set(start + count);
        if !done.is_null() {
            // SAFETY: a non-null place for the count (VST3 API).
            unsafe { *done = count as int32 };
        }
        kResultOk
    }

    unsafe fn seek(&self, pos: int64, mode: int32, result: *mut int64) -> tresult {
        let length = self.data.borrow().len() as i64;
        let base = match mode {
            0 => 0,
            1 => self.position.get() as i64,
            2 => length,
            _ => return kInvalidArgument,
        };
        let Ok(position) = usize::try_from(base + pos) else {
            return kInvalidArgument;
        };
        self.position.set(position);
        if !result.is_null() {
            // SAFETY: a non-null place for the position (VST3 API).
            unsafe { *result = position as int64 };
        }
        kResultOk
    }

    unsafe fn tell(&self, pos: *mut int64) -> tresult {
        if pos.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: a non-null place for the position (VST3 API).
        unsafe { *pos = self.position.get() as int64 };
        kResultOk
    }
}

/// The points of one parameter in one block.
pub(crate) struct ParamQueue {
    id: Cell<ParamID>,
    points: [Cell<(int32, ParamValue)>; QUEUE_POINTS],
    count: Cell<usize>,
}

impl Class for ParamQueue {
    type Interfaces = (IParamValueQueue,);
}

impl ParamQueue {
    fn new() -> Self {
        Self {
            id: Cell::new(0),
            points: std::array::from_fn(|_| Cell::new((0, 0.0))),
            count: Cell::new(0),
        }
    }

    /// Add a point. A full queue replaces its last point.
    fn add(&self, offset: int32, value: ParamValue) -> usize {
        let count = self.count.get();
        let index = count.min(QUEUE_POINTS - 1);
        self.points[index].set((offset, value));
        self.count.set(index + 1);
        index
    }

    /// Give the last value of the block.
    fn last(&self) -> Option<ParamValue> {
        let count = self.count.get();
        (count > 0).then(|| self.points[count - 1].get().1)
    }
}

impl IParamValueQueueTrait for ParamQueue {
    unsafe fn getParameterId(&self) -> ParamID {
        self.id.get()
    }

    unsafe fn getPointCount(&self) -> int32 {
        self.count.get() as int32
    }

    unsafe fn getPoint(&self, index: int32, offset: *mut int32, value: *mut ParamValue) -> tresult {
        let Some(point) = usize::try_from(index)
            .ok()
            .filter(|i| *i < self.count.get())
            .map(|i| self.points[i].get())
        else {
            return kInvalidArgument;
        };
        if offset.is_null() || value.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: two non-null places for the result (VST3 API).
        unsafe {
            *offset = point.0;
            *value = point.1;
        }
        kResultOk
    }

    unsafe fn addPoint(&self, offset: int32, value: ParamValue, index: *mut int32) -> tresult {
        let at = self.add(offset, value);
        if !index.is_null() {
            // SAFETY: a non-null place for the index (VST3 API).
            unsafe { *index = at as int32 };
        }
        kResultOk
    }
}

/// The parameter changes of one block, with a fixed number of queues.
pub(crate) struct ParamChanges {
    queues: Vec<ComWrapper<ParamQueue>>,
    count: Cell<usize>,
}

impl Class for ParamChanges {
    type Interfaces = (IParameterChanges,);
}

impl ParamChanges {
    /// Make a list with room for `capacity` parameters (at least one).
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            queues: (0..capacity.max(1))
                .map(|_| ComWrapper::new(ParamQueue::new()))
                .collect(),
            count: Cell::new(0),
        }
    }

    /// Give the queue of `id`, or a new queue. `None` if the list is full.
    fn queue(&self, id: ParamID) -> Option<(usize, &ParamQueue)> {
        let count = self.count.get();
        if let Some(index) = self.queues[..count].iter().position(|q| q.id.get() == id) {
            return Some((index, &self.queues[index]));
        }
        let queue = self.queues.get(count)?;
        queue.id.set(id);
        queue.count.set(0);
        self.count.set(count + 1);
        Some((count, queue))
    }

    /// Add a point for the parameter `id`. A full list drops it.
    pub(crate) fn add(&self, id: ParamID, offset: i32, value: ParamValue) {
        if let Some((_, queue)) = self.queue(id) {
            queue.add(offset, value);
        }
    }

    /// Call `use_change` with the last value of each parameter, then empty the list.
    pub(crate) fn drain(&self, mut use_change: impl FnMut(ParamID, ParamValue)) {
        for queue in &self.queues[..self.count.get()] {
            if let Some(value) = queue.last() {
                use_change(queue.id.get(), value);
            }
        }
        self.count.set(0);
    }

    /// Empty the list.
    pub(crate) fn clear(&self) {
        self.count.set(0);
    }
}

impl IParameterChangesTrait for ParamChanges {
    unsafe fn getParameterCount(&self) -> int32 {
        self.count.get() as int32
    }

    unsafe fn getParameterData(&self, index: int32) -> *mut IParamValueQueue {
        usize::try_from(index)
            .ok()
            .filter(|i| *i < self.count.get())
            .and_then(|i| self.queues[i].as_com_ref::<IParamValueQueue>())
            .map_or(std::ptr::null_mut(), |queue| queue.as_ptr())
    }

    unsafe fn addParameterData(
        &self,
        id: *const ParamID,
        index: *mut int32,
    ) -> *mut IParamValueQueue {
        if id.is_null() {
            return std::ptr::null_mut();
        }
        // SAFETY: a non-null parameter ID from the plugin (VST3 API).
        let id = unsafe { *id };
        let Some((at, _)) = self.queue(id) else {
            return std::ptr::null_mut();
        };
        if !index.is_null() {
            // SAFETY: a non-null place for the index (VST3 API).
            unsafe { *index = at as int32 };
        }
        self.queues[at]
            .as_com_ref::<IParamValueQueue>()
            .map_or(std::ptr::null_mut(), |queue| queue.as_ptr())
    }
}

/// The note events of one block, with a fixed capacity.
pub(crate) struct EventList {
    events: Vec<Cell<Event>>,
    count: Cell<usize>,
}

impl Class for EventList {
    type Interfaces = (IEventList,);
}

impl EventList {
    /// Make a list with room for `capacity` events.
    pub(crate) fn new(capacity: usize) -> Self {
        // SAFETY: `Event` is a plain C struct: all zero bytes are a valid value.
        let empty: Event = unsafe { std::mem::zeroed() };
        Self {
            events: (0..capacity).map(|_| Cell::new(empty)).collect(),
            count: Cell::new(0),
        }
    }

    /// Add an event. A full list drops it.
    pub(crate) fn push(&self, event: Event) {
        let count = self.count.get();
        if let Some(slot) = self.events.get(count) {
            slot.set(event);
            self.count.set(count + 1);
        }
    }

    /// Empty the list.
    pub(crate) fn clear(&self) {
        self.count.set(0);
    }
}

impl IEventListTrait for EventList {
    unsafe fn getEventCount(&self) -> int32 {
        self.count.get() as int32
    }

    unsafe fn getEvent(&self, index: int32, event: *mut Event) -> tresult {
        let Some(value) = usize::try_from(index)
            .ok()
            .filter(|i| *i < self.count.get())
            .map(|i| self.events[i].get())
        else {
            return kInvalidArgument;
        };
        if event.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: a non-null place for the event (VST3 API).
        unsafe { *event = value };
        kResultOk
    }

    unsafe fn addEvent(&self, event: *mut Event) -> tresult {
        if event.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: a non-null event from the plugin (VST3 API).
        self.push(unsafe { *event });
        kResultOk
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_writes_reads_and_seeks() {
        let stream = MemoryStream::default();
        let mut bytes = *b"abcdef";
        let mut done = 0;
        // SAFETY: valid buffers for the calls.
        unsafe {
            stream.write(bytes.as_mut_ptr().cast(), 6, &mut done);
            assert_eq!(done, 6);
            stream.seek(1, 0, std::ptr::null_mut());
            let mut out = [0u8; 3];
            stream.read(out.as_mut_ptr().cast(), 3, &mut done);
            assert_eq!(&out, b"bcd");
            stream.read(out.as_mut_ptr().cast(), 3, &mut done);
            assert_eq!(done, 2, "the end of the stream cuts the read");
        }
        assert_eq!(stream.bytes(), b"abcdef");
    }

    #[test]
    fn param_changes_keep_one_queue_per_parameter() {
        let changes = ParamChanges::new(2);
        changes.add(7, 0, 0.1);
        changes.add(7, 10, 0.2);
        changes.add(9, 5, 0.5);
        changes.add(11, 5, 0.9);
        let mut seen = Vec::new();
        changes.drain(|id, value| seen.push((id, value)));
        assert_eq!(
            seen,
            [(7, 0.2), (9, 0.5)],
            "the third parameter does not fit"
        );
        // SAFETY: a call without pointers.
        assert_eq!(unsafe { changes.getParameterCount() }, 0);
    }

    #[test]
    fn wide_text_round_trips_and_is_cut() {
        let mut buffer = [0 as TChar; 4];
        copy_wstring("Sounder", &mut buffer);
        assert_eq!(wstring(&buffer), "Sou");
    }
}
