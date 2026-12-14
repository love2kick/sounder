//! Real-time audio engine of Sounder: render graph, transport, clip playback
//! and mixer.
//!
//! The audio thread runs the code of this crate. It must not allocate memory,
//! lock a mutex or do I/O.
