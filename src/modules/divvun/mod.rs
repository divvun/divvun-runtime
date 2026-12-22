mod blanktag;
pub(crate) mod cgspell;
pub(crate) mod suggest;

#[cfg(test)]
#[cfg(feature = "fs")]
mod cgspell_check_first_tests;

#[cfg(test)]
#[cfg(feature = "fs")]
mod cgspell_error_model_tests;

#[cfg(test)]
mod cgspell_readings_tests;

#[cfg(test)]
mod cgspell_stream_tests;

pub use blanktag::Blanktag;
pub use cgspell::Cgspell;
pub use suggest::{GrammarErr, GrammarOutput, Suggest};
