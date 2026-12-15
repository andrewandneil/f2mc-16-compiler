//! An assembler, linker and S-record converter for the Fujitsu F2MC-16
//! family, compatible with Softune's FASM907S, FLNK907S and F2MS.

pub mod assemble;
pub mod encode;
pub mod expr;
pub mod obj;
pub mod syntax;
pub mod value;
pub mod abs;
pub mod link;
pub mod srec;
pub mod archive;
