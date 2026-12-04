//! DrawingML feature codecs.
mod charts;
pub(crate) use charts::chart_space;
#[cfg(feature = "layout-bridge")]
pub(crate) use charts::chart_space_with_axes;
mod pictures;
mod placement;
mod shapes;
