#![cfg_attr(not(feature = "std"), no_std)]
#![feature(core_io)]

mod error;
mod io;
pub mod udp;
pub mod zippy;

extern crate alloc;
