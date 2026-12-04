//! Reads Switch game dumps (NSP, NSZ, XCI, XCZ) with the user's own keys: what each one holds, and the name, icon
//! and versions of the games, updates and DLC in them. Only headers, content meta and control data are read.

pub mod convert;
pub mod crypto;
pub mod error;
pub mod gametdb;
pub mod io;
pub mod keys;
pub mod meta;
pub mod nca;
pub mod ncz;
pub mod partition;
pub mod scan;

pub use error::{Error, Result};
pub use keys::Keys;
