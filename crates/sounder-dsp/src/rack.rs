//! The parameters of a rack: 8 macros, the chain selector and the mix.
//!
//! The engine keeps the chains of a rack (see `sounder_engine`). The project
//! model has the chains and the macro mappings (`sounder_model::rack`).

use crate::param::{ParamInfo, Unit};

/// The number of macros.
pub const MACROS: usize = 8;

/// Parameter index: the chain selector, from 0 to 127.
pub const SELECTOR: usize = MACROS;

/// Parameter index: the mix of an audio rack, from 0 (input) to 1 (chains).
pub const MIX: usize = MACROS + 1;

/// The parameters of a rack.
pub static PARAMS: [ParamInfo; MACROS + 2] = [
    macro_param("Macro 1"),
    macro_param("Macro 2"),
    macro_param("Macro 3"),
    macro_param("Macro 4"),
    macro_param("Macro 5"),
    macro_param("Macro 6"),
    macro_param("Macro 7"),
    macro_param("Macro 8"),
    ParamInfo::linear("Chain select", 0.0, 127.0, 0.0, Unit::None)
        .in_group("Chains")
        .kept(),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent)
        .in_group("Chains")
        .gentle(),
];

const fn macro_param(name: &'static str) -> ParamInfo {
    ParamInfo::linear(name, 0.0, 1.0, 0.0, Unit::Percent)
        .in_group("Macros")
        .gentle()
}
