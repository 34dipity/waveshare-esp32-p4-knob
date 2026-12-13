macro_rules! bench {
    ($rig:ident, $bench:ident, $($args:tt)+) => {
        device_preview::bench!($rig, $bench, $($args)+);
        $bench.frame_limit = 128 * 1024 * 1024 / device_preview::board::FRAME_BYTES;
    };
}

mod bound;
mod e2e;
mod model;
mod random;
