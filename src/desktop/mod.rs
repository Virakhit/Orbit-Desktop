mod model;
mod native;
mod settings;
mod ui;
mod worker;
type Fallible<T> = Result<T, &'static str>;
pub use ui::run;
