//! Library of LiberlTool and LiberlCompare: the liberl module (game formats, jobs, comparison), pack (the encrypted data.dat), lang (interface language), error_log (run log).
//!
//! Библиотека LiberlTool и LiberlCompare: модуль liberl (форматы игр, задания, сверка), pack (зашифрованный data.dat), lang (язык интерфейса), error_log (журнал запусков).

pub mod liberl;
pub mod pack;
pub mod lang;
pub mod error_log;
pub mod crash;
pub mod ttf_glyphs;
pub mod pack_build;

#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;
