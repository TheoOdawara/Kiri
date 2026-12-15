//! Model providers, one file each.

pub(crate) mod catalog;
pub(crate) mod openai_compatible;

pub(crate) use openai_compatible::{ProviderError, ProviderEvent, ReplyEnd};
