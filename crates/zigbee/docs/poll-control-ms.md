Quarter seconds in milliseconds, the one place where the attributes' unit
becomes the core's. The largest interval of Table 3-132, 0x6E0000 quarter
seconds (8 hours short of 21 days), is 1 802 240 000 ms and fits a `u32`;
a larger value saturates at `u32::MAX` rather than wrapping, but no value
above [`MAX_QS`](MAX_QS) passes [`Intervals::valid`].
