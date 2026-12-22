mod highlight;
#[cfg(feature = "html")]
mod html;
#[cfg(feature = "terminal")]
mod terminal;

pub use highlight::*;
#[cfg(feature = "html")]
pub use html::highlight_to_html;
#[cfg(feature = "terminal")]
pub use terminal::{highlight_to_terminal, highlight_to_terminal_with_theme, supports_color};
