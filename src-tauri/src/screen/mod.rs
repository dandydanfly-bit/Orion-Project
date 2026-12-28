pub mod watcher;

pub use watcher::{
    capture_clean_frame_now, compute_pixel_diff, downscale_and_encode_jpeg, spawn_screen_watcher,
};
