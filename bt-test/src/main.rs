//! Run this on two computers, close together, with Bluetooth on. Each one tries
//! both jobs at once: being found by the other, and finding it.
#![cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
mod pieces;

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod run;

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn main() { run::main() }

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn main() { println!("This test is for Mac and Windows only."); }
