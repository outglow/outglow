#[doc = include_str!("../docs/fwlog-macro.md")]
#[cfg(feature = "fwlog")]
#[macro_export]
macro_rules! fwlog {
    (if $cond:expr, $hal:expr, $ev:ident($($arg:expr),* $(,)?)) => {
        if $cond {
            $crate::fwlog!($hal, $ev($($arg),*))
        }
    };
    ($hal:expr, $ev:ident($($arg:expr),* $(,)?)) => {{
        #[allow(unused_imports)]
        use $crate::hal::Platform as _;
        $hal.trace($crate::fwlog::ev::$ev($($arg),*))
    }};
}

#[doc = include_str!("../docs/fwlog-macro.md")]
#[cfg(not(feature = "fwlog"))]
#[macro_export]
macro_rules! fwlog {
    ($($t:tt)*) => {};
}
