pub mod watcher;

pub use watcher::{
    capture_clean_frame_now, capture_clean_frame_with_stats, compute_pixel_diff,
    downscale_and_encode_jpeg, spawn_screen_watcher,
};
