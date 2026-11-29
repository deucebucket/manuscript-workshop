//! Overlay layers in compact form, shared by the HTTP server and the native app: part merging,
//! the WSOV binary format, an on-disk cache keyed by record versions, and CSS colour parsing.
mod cache;
mod colour;
pub mod mesh;
pub mod wsov;

pub use cache::{group_parts, split_part, tag_of, CacheError, LayerParts, Loaded, OverlayCache};
pub use colour::parse_css_colour;
pub use wsov::{decode, encode, extra_bytes, merge, without_extra, Extra, Meta, OverlayGeom, WsovError, MEDIA_TYPE};
