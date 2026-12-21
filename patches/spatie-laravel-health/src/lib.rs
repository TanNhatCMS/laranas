#![cfg_attr(not(doctest), doc = include_str!("../README.md"))]

#[cfg(feature = "service-clients")]
pub mod adapters;
pub mod checks;
pub mod config;
pub mod engine;
mod error;
pub mod events;
pub mod integration;
pub mod notifications;
mod registration;
mod results;
pub mod stores;
pub mod web;

pub use engine::{
    Check, CheckResult, Context, Health, RegisteredCheck, RunOptions, Snapshot, Status,
};
pub use error::{Error, Result};

#[cfg(doctest)]
include!(concat!(env!("OUT_DIR"), "/guides.rs"));
