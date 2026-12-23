mod agent;
mod control;
mod emergency;
#[cfg(test)]
mod interactive;
mod marks;
mod model;
mod native;
mod notepad;
mod services;
mod session;
mod settings;
mod ui;
mod voice;
mod worker;
type Fallible<T> = Result<T, &'static str>;
pub use ui::run;
pub mod core_live;
mod core_native;
